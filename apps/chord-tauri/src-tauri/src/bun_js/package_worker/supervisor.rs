//! Stable package/handler identities survive disposable worker processes.
//!
//! A worker also exits once its package has gone unused for a while, unless the package
//! has work of its own between requests. The next request, or Chord Mode starting
//! (`warm`), starts a new one and restores its handlers, as after a crash.

use super::*;
use crate::app::desktop_app::ObservedApp;
use tokio::sync::{Mutex as AsyncMutex, Semaphore};
use tokio::time::Instant;

const HEALTHY_WINDOW: Duration = Duration::from_secs(60);

/// How long a worker may go unused before it exits. Each is a whole Bun process, about
/// 13 MB. A pause between chords keeps it; starting it again takes 0.2–0.6 s, which
/// Chord Mode hides by starting it while the chord is typed.
pub(super) const IDLE_EXIT: Duration = Duration::from_secs(120);

/// The same for a worker that has only registered its handlers. Loading starts one for every
/// package with JS, and most of those go unused, so they don't stay as long as one in use.
pub(super) const REGISTERED_EXIT: Duration = Duration::from_secs(5);

struct Registration {
    /// The request as it was sent. It includes the handler's whole chords file, which
    /// takes about ten times the memory once parsed.
    message: Message,
    /// The handler's ID in the current worker, or why it didn't load there.
    remote_id: Result<String, String>,
}

struct State {
    worker: Arc<PackageWorker>,
    registrations: HashMap<String, Registration>,
    registration_order: Vec<String>,
    started: Instant,
    failed_worker: Option<String>,
    failures: u32,
    restart_at: Instant,
    /// The worker exited because it went unused, not because it failed: it starts again
    /// on the next request, without backoff, and the failure restarter leaves it.
    retired: bool,
}

impl State {
    /// The first restart is immediate. Each one after it waits twice as long, up to 30 seconds.
    fn postpone_restart(&mut self) {
        self.failures = self.failures.saturating_add(1);
        let delay = match self.failures {
            1 => Duration::ZERO,
            failures => Duration::from_millis(250 << (failures - 2).min(7)),
        };
        self.restart_at = Instant::now() + delay.min(Duration::from_secs(30));
    }

    fn observe_failure(&mut self) {
        if self.failed_worker.as_deref() == Some(&self.worker.id) {
            return;
        }
        self.failed_worker = Some(self.worker.id.clone());
        if self.worker.stopped.load(Ordering::Acquire) {
            // Cancelled by Chord, so it starts again at once.
            self.restart_at = Instant::now();
            return;
        }
        if self.started.elapsed() >= HEALTHY_WINDOW {
            self.failures = 0;
        }
        self.postpone_restart();
    }
}

pub(super) struct PackageSupervisor {
    pub(super) id: String,
    name: String,
    executable: PathBuf,
    config: WorkerConfig,
    handle: Option<AppHandle>,
    action_timeout: Duration,
    state: AsyncMutex<State>,
    // This separate pointer lets cancellation/shutdown interrupt a busy action
    // without waiting for its async state lock.
    active: Mutex<Arc<PackageWorker>>,
    slots: Semaphore,
    stopped: AtomicBool,
    /// The chords this worker keeps handlers' values for.
    sequences: Mutex<HashSet<String>>,
    lifecycle: mpsc::Sender<(ObservedApp, bool)>,
    /// Told by a worker that failed or was stopped, and when the package is unloaded.
    worker_ended: Arc<Notify>,
    idle_exit: Duration,
    registered_exit: Duration,
    /// Nothing but registering handlers has used the package yet, so `registered_exit` counts
    /// instead of `idle_exit`. Also cleared by finding work of its own, which may be brief:
    /// the package is then asked again after `idle_exit`.
    only_registered: AtomicBool,
    last_used: Mutex<Instant>,
    /// Told when the package is used, so the idle exit counts from then, and on unload.
    used: Arc<Notify>,
}

impl PackageSupervisor {
    pub(super) async fn spawn(
        executable: &Path,
        name: String,
        config: WorkerConfig,
        handle: Option<AppHandle>,
        action_timeout: Duration,
        idle_exit: Duration,
        registered_exit: Duration,
    ) -> Result<Arc<Self>> {
        let worker_ended = Arc::new(Notify::new());
        let worker = PackageWorker::spawn(
            executable,
            name.clone(),
            config.clone(),
            handle.clone(),
            action_timeout,
            worker_ended.clone(),
        )
        .await?;
        let (lifecycle, mut lifecycle_events) = mpsc::channel(QUEUE_CAPACITY);
        let supervisor = Arc::new(Self {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            executable: executable.into(),
            config,
            handle,
            action_timeout,
            active: Mutex::new(worker.clone()),
            state: AsyncMutex::new(State {
                worker,
                registrations: HashMap::new(),
                registration_order: Vec::new(),
                started: Instant::now(),
                failed_worker: None,
                failures: 0,
                restart_at: Instant::now(),
                retired: false,
            }),
            slots: Semaphore::new(QUEUE_CAPACITY),
            stopped: AtomicBool::new(false),
            sequences: Mutex::default(),
            lifecycle,
            worker_ended: worker_ended.clone(),
            idle_exit,
            registered_exit,
            only_registered: AtomicBool::new(true),
            last_used: Mutex::new(Instant::now()),
            used: Arc::new(Notify::new()),
        });
        let weak = Arc::downgrade(&supervisor);
        tokio::spawn(async move {
            // Replaces a failed worker as soon as it fails, so the next chord finds a
            // ready one. Nothing is held during a backoff, so requests can say why they fail.
            loop {
                worker_ended.notified().await;
                loop {
                    let retry_at = {
                        let Some(supervisor) = weak.upgrade() else {
                            return;
                        };
                        if supervisor.stopped.load(Ordering::Acquire) {
                            return;
                        }
                        let mut state = supervisor.state.lock().await;
                        if state.retired || supervisor.ensure_ready(&mut state).await.is_ok() {
                            break;
                        }
                        state.restart_at
                    };
                    tokio::select! {
                        _ = tokio::time::sleep_until(retry_at) => {}
                        _ = worker_ended.notified() => {}
                    }
                }
            }
        });
        let weak = Arc::downgrade(&supervisor);
        tokio::spawn(async move {
            // One at a time, so a package never hears that an app quit before it launched.
            while let Some((app, launch)) = lifecycle_events.recv().await {
                let Some(supervisor) = weak.upgrade() else {
                    return;
                };
                if let Err(error) = supervisor.request(Request::Lifecycle { app, launch }).await {
                    log::warn!("Package lifecycle callback failed: {error:#}");
                }
            }
        });
        let weak = Arc::downgrade(&supervisor);
        let used = supervisor.used.clone();
        tokio::spawn(async move {
            // Waits on a timer to the idle deadline, which each use moves, and on the next
            // use while the worker is gone or busy with work of its own. Nothing polls it.
            loop {
                let due = {
                    let Some(supervisor) = weak.upgrade() else {
                        return;
                    };
                    if supervisor.stopped.load(Ordering::Acquire) {
                        return;
                    }
                    *supervisor.last_used.lock() + supervisor.exits_after()
                };
                tokio::select! {
                    _ = tokio::time::sleep_until(due) => {}
                    _ = used.notified() => continue,
                }
                let Some(supervisor) = weak.upgrade() else {
                    return;
                };
                let next = supervisor.retire_if_unused().await;
                drop(supervisor);
                if next == IdleCheck::WaitForUse {
                    used.notified().await;
                }
            }
        });
        Ok(supervisor)
    }

    /// How long the worker may go unused now.
    fn exits_after(&self) -> Duration {
        if self.only_registered.load(Ordering::Acquire) {
            self.registered_exit
        } else {
            self.idle_exit
        }
    }

    /// Notes a use of the package, from which the idle exit counts again.
    fn touch(&self) {
        *self.last_used.lock() = Instant::now();
        self.used.notify_one();
    }

    /// Stops the worker if the package has gone unused for `exits_after` and has no
    /// work of its own.
    async fn retire_if_unused(&self) -> IdleCheck {
        // A request holds the state for as long as it runs, and touches when it ends.
        let Ok(mut state) = self.state.try_lock() else {
            return IdleCheck::WaitForUse;
        };
        if self.stopped.load(Ordering::Acquire)
            || state.retired
            || state.worker.failure.lock().is_some()
        {
            // Gone already, or failed and left to the restarter, which touches.
            return IdleCheck::WaitForUse;
        }
        let exits_after = self.exits_after();
        if self.last_used.lock().elapsed() < exits_after {
            return IdleCheck::Recheck;
        }
        if !self.sequences.lock().is_empty() {
            // A chord being typed, or a loop, still needs them. Releasing them asks again.
            return IdleCheck::WaitForUse;
        }
        // Asked of the worker itself, not through `request`, which would count as a use.
        let own_work = state.worker.request(Request::HasOwnWork).await;
        if !matches!(own_work, Ok(serde_json::Value::Bool(false))) {
            // It has, or can't say. The next use moves the deadline and asks again.
            if self.only_registered.swap(false, Ordering::AcqRel) {
                return IdleCheck::Recheck;
            }
            return IdleCheck::WaitForUse;
        }
        log::info!(
            "package {} worker exited after {} s unused; it starts again when needed",
            self.name,
            exits_after.as_secs()
        );
        state.retired = true;
        state.worker.stop();
        IdleCheck::WaitForUse
    }

    /// Starts the worker again if it exited while unused, and counts this as a use.
    pub(super) async fn warm(&self) {
        self.only_registered.store(false, Ordering::Release);
        {
            let mut state = self.state.lock().await;
            if state.retired
                && let Err(error) = self.ensure_ready(&mut state).await
            {
                log::warn!("package {} worker did not start: {error:#}", self.name);
            }
        }
        self.touch();
    }

    async fn ensure_ready(&self, state: &mut State) -> Result<()> {
        ensure!(
            !self.stopped.load(Ordering::Acquire),
            "package {} was unloaded",
            self.name
        );
        if state.worker.failure.lock().is_none() {
            return Ok(());
        }
        // A worker that exited while unused starts again at once.
        let retired = std::mem::take(&mut state.retired);
        if !retired {
            state.observe_failure();
        }
        let backoff = state.restart_at.saturating_duration_since(Instant::now());
        ensure!(
            retired || backoff.is_zero(),
            "package {} keeps failing; it starts again in {:.1} s",
            self.name,
            backoff.as_secs_f32()
        );
        state.worker.stop();
        let restored = async {
            let worker = PackageWorker::spawn(
                &self.executable,
                self.name.clone(),
                self.config.clone(),
                self.handle.clone(),
                self.action_timeout,
                self.worker_ended.clone(),
            )
            .await?;
            // Publish before registration, so abort/shutdown can stop startup
            // factories too. Failed restoration never exposes partial mappings.
            *self.active.lock() = worker.clone();
            ensure!(
                !self.stopped.load(Ordering::Acquire),
                "package {} was unloaded",
                self.name
            );
            let mut ids = HashMap::new();
            for id in &state.registration_order {
                let registration = &state.registrations[id];
                let restored = worker.send(registration.message.clone()).await;
                let restored = match restored {
                    Err(error) if worker.failure.lock().is_some() => return Err(error),
                    restored => restored,
                };
                // A factory that throws costs only its own handler, as when it first loads.
                let restored = restored.and_then(|remote| {
                    let remote = remote.as_str().context("invalid restored handler ID")?;
                    Ok(remote.to_string())
                });
                let restored = restored.map_err(|error| {
                    log::warn!(
                        "a handler of package {} did not load again: {error:#}",
                        self.name
                    );
                    format!("{error:#}")
                });
                ids.insert(id.clone(), restored);
            }
            ensure!(
                !self.stopped.load(Ordering::Acquire),
                "package {} was unloaded",
                self.name
            );
            Ok::<_, anyhow::Error>((worker, ids))
        }
        .await;
        match restored {
            Ok((worker, ids)) => {
                for (id, remote_id) in ids {
                    state.registrations.get_mut(&id).unwrap().remote_id = remote_id;
                }
                state.worker = worker;
                // The values went with the previous worker.
                self.sequences.lock().clear();
                state.started = Instant::now();
                state.failed_worker = None;
                if retired {
                    log::info!("package {} worker started again", self.name);
                } else {
                    log::info!("package {} worker restarted; handlers restored", self.name);
                }
                // The idle exit counts from the new worker, also when no request started it.
                self.touch();
                Ok(())
            }
            Err(error) => {
                // From here on it is a failure, which the restarter retries with backoff.
                self.active.lock().stop();
                state.postpone_restart();
                log::warn!(
                    "package {} worker recovery failed: {error:#}; retrying with backoff",
                    self.name
                );
                Err(error.context(format!(
                    "package {} worker recovery failed; will retry automatically",
                    self.name
                )))
            }
        }
    }

    pub(super) async fn request(&self, request: Request) -> Result<serde_json::Value> {
        let _slot = self
            .slots
            .try_acquire()
            .map_err(|_| anyhow::anyhow!("package {} request queue is full", self.name))?;
        let mut state = self.state.lock().await;
        ensure!(
            !self.stopped.load(Ordering::Acquire),
            "package {} was unloaded",
            self.name
        );
        if let Request::RetainHandlers(ids) = &request {
            let keep: HashSet<_> = ids.iter().map(String::as_str).collect();
            state
                .registrations
                .retain(|id, _| keep.contains(id.as_str()));
            state
                .registration_order
                .retain(|id| keep.contains(id.as_str()));
        }
        if matches!(
            request,
            Request::ReleaseSequences(_) | Request::RetainHandlers(_)
        ) && state.worker.failure.lock().is_some()
        {
            // A dead VM has no sequence values to release. Pruned registrations
            // are already reflected in the next background restoration.
            return Ok(serde_json::Value::Null);
        }
        if matches!(request, Request::Lifecycle { .. }) && state.retired {
            // Only a package without lifecycle callbacks is let go while unused.
            return Ok(serde_json::Value::Null);
        }
        let is_invoke = matches!(request, Request::Invoke { .. });
        if is_invoke {
            self.only_registered.store(false, Ordering::Release);
        }
        let is_use = is_invoke || matches!(request, Request::Register { .. });
        let result = self.request_ready(&mut state, request).await;
        if is_use {
            self.touch();
        } else {
            // Apps launching, or chords of other packages, don't keep an unused worker.
            self.used.notify_one();
        }
        result
    }

    /// Tells the package about an app. Doesn't wait, and keeps the order of these calls.
    pub(super) fn notify_lifecycle(&self, app: ObservedApp, launch: bool) {
        if self.lifecycle.try_send((app, launch)).is_err() {
            log::warn!(
                "package {} is too busy to hear about more apps launching or quitting",
                self.name
            );
        }
    }

    /// Which of these chords the package keeps values for. They count as released from here on.
    pub(super) fn take_sequences(&self, ids: &[String]) -> Vec<String> {
        let mut kept = self.sequences.lock();
        ids.iter().filter(|id| kept.remove(*id)).cloned().collect()
    }

    async fn request_ready(
        &self,
        state: &mut State,
        mut request: Request,
    ) -> Result<serde_json::Value> {
        self.ensure_ready(state).await?;
        match &mut request {
            Request::Invoke { action, .. } => {
                let registration = state
                    .registrations
                    .get(&action.handler_id)
                    .context("package handler is no longer registered")?;
                action.handler_id = registration
                    .remote_id
                    .clone()
                    .map_err(anyhow::Error::msg)
                    .context("this handler didn't load when its package started again")?;
                self.sequences.lock().extend(action.sequence_id.clone());
            }
            Request::RetainHandlers(ids) => {
                *ids = ids
                    .iter()
                    .filter_map(|id| {
                        let registration = state.registrations.get(id)?;
                        registration.remote_id.clone().ok()
                    })
                    .collect();
            }
            _ => {}
        }
        // Send once. A disconnected action may already have changed the app;
        // recovery restores factories but never replays the interrupted action.
        let message = state.worker.message(&request)?;
        let registration = matches!(request, Request::Register { .. }).then(|| message.clone());
        drop(request);
        let result = state.worker.send(message).await;
        if state.worker.failure.lock().is_some() {
            state.observe_failure();
        }
        let value = result?;
        if let Some(message) = registration {
            let remote_id = value
                .as_str()
                .context("invalid handler ID from package worker")?
                .to_string();
            let id = uuid::Uuid::new_v4().to_string();
            state.registration_order.push(id.clone());
            state.registrations.insert(
                id.clone(),
                Registration {
                    message,
                    remote_id: Ok(remote_id),
                },
            );
            return Ok(serde_json::Value::String(id));
        }
        Ok(value)
    }

    pub(super) fn abort(&self) {
        self.active.lock().stop();
    }

    pub(super) fn is_running(&self) -> bool {
        !self.stopped.load(Ordering::Acquire)
    }

    pub(super) fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.worker_ended.notify_one();
        self.used.notify_one();
        self.abort();
    }
}

#[derive(PartialEq)]
enum IdleCheck {
    /// The deadline moved; wait for the new one.
    Recheck,
    /// Nothing to do until the package is used again.
    WaitForUse,
}

impl Drop for PackageSupervisor {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::HandlerChordAction;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let root =
                std::env::temp_dir().join(format!("chord-recovery-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(root.join("js")).unwrap();
            std::fs::write(root.join("package.json"), r#"{"name":"recovery-fixture"}"#).unwrap();
            Self(root)
        }

        async fn supervisor(&self) -> Arc<PackageSupervisor> {
            self.spawn_supervisor(Duration::from_millis(500), IDLE_EXIT, IDLE_EXIT)
                .await
        }

        async fn supervisor_exiting_after(&self, idle_exit: Duration) -> Arc<PackageSupervisor> {
            self.spawn_supervisor(Duration::from_secs(10), idle_exit, idle_exit)
                .await
        }

        async fn spawn_supervisor(
            &self,
            action_timeout: Duration,
            idle_exit: Duration,
            registered_exit: Duration,
        ) -> Arc<PackageSupervisor> {
            let executable = PathBuf::from(
                std::env::var_os("CHORD_PACKAGE_TEST_HOST")
                    .expect("set CHORD_PACKAGE_TEST_HOST to the freshly built chord executable"),
            );
            PackageSupervisor::spawn(
                &executable,
                "recovery-fixture".into(),
                WorkerConfig {
                    root: self.0.clone(),
                    cwd: self.0.clone(),
                },
                None,
                action_timeout,
                idle_exit,
                registered_exit,
            )
            .await
            .unwrap()
        }

        /// Registers the default export of a module with this source.
        async fn register_source(
            &self,
            supervisor: &PackageSupervisor,
            name: &str,
            source: &str,
        ) -> String {
            let module = self.0.join("js").join(format!("{name}.js"));
            std::fs::write(&module, source).unwrap();
            supervisor
                .request(Request::Register {
                    module: module.to_string_lossy().into_owned(),
                    raw: serde_json::json!({"name":"fixture"}),
                    pathslug: "fixture.toml".into(),
                    app_id: None,
                    args: vec![],
                })
                .await
                .unwrap()
                .as_str()
                .unwrap()
                .to_string()
        }

        async fn register(&self, supervisor: &PackageSupervisor, label: &str) -> String {
            let ledger = serde_json::to_string(&self.0.join("actions.json")).unwrap();
            let marker = serde_json::to_string(&self.0.join("crashed")).unwrap();
            let module = self.0.join("js/fixture.js");
            std::fs::write(
                &module,
                format!(
                    r#"
export default function(label) {{
    (globalThis.factoryOrder ??= []).push(label);
    return async function(mode) {{
        const ledger = Bun.file({ledger});
        const actions = await ledger.exists() ? await ledger.json() : [];
        actions.push(label + ":" + mode);
        await Bun.write(ledger, JSON.stringify(actions));
        if (mode === "abort-once" && !await Bun.file({marker}).exists()) {{
            await Bun.write({marker}, "crashed");
            process.abort();
        }}
        if (mode === "hang") await new Promise(() => {{}});
        if (mode === "throw") throw new Error("ordinary handler exception");
        if (mode === "order" && globalThis.factoryOrder.join(",") !== "first,second")
            throw new Error("factory order changed during recovery");
    }};
}}
"#
                ),
            )
            .unwrap();
            supervisor
                .request(Request::Register {
                    module: module.to_string_lossy().into_owned(),
                    raw: serde_json::json!({"name":"fixture"}),
                    pathslug: "fixture.toml".into(),
                    app_id: None,
                    args: vec![label.into()],
                })
                .await
                .unwrap()
                .as_str()
                .unwrap()
                .to_string()
        }

        fn actions(&self) -> Vec<String> {
            serde_json::from_slice(&std::fs::read(self.0.join("actions.json")).unwrap()).unwrap()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn invoke(id: &str, mode: &str) -> Request {
        Request::Invoke {
            action: HandlerChordAction {
                handler_id: id.into(),
                event_args: vec![mode.into()],
                input: "fixture".into(),
                sequence_id: None,
                assign_to: None,
                keyboard_event: None,
                focused_window_id: None,
            },
            app_id: None,
            count: 1,
        }
    }

    #[tokio::test]
    #[ignore = "requires a freshly built chord executable; see tests/package-isolation/README.md"]
    async fn supervisor_restores_handlers_without_replaying_actions_or_blocking_other_packages() {
        let fixture = Fixture::new();
        let supervisor = fixture.supervisor().await;
        let first = fixture.register(&supervisor, "first").await;
        let second = fixture.register(&supervisor, "second").await;
        let stable_id = supervisor.id.clone();
        let original_pid = supervisor.active.lock().process.child.lock().id();
        let peer_fixture = Fixture::new();
        let peer = peer_fixture.supervisor().await;
        let peer_id = peer_fixture.register(&peer, "peer").await;
        let peer_pid = peer.active.lock().process.child.lock().id();
        let (failed, healthy) = tokio::join!(
            supervisor.request(invoke(&first, "abort-once")),
            tokio::time::timeout(
                Duration::from_millis(500),
                peer.request(invoke(&peer_id, "healthy"))
            ),
        );
        assert!(
            failed
                .unwrap_err()
                .to_string()
                .contains("exited or disconnected")
        );
        healthy
            .expect("another package's crash blocked a healthy worker")
            .unwrap();
        // No invocation triggers this restart: verify idle background recovery.
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if supervisor.active.lock().process.child.lock().id() != original_pid {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the failed worker was not replaced automatically");
        supervisor.request(invoke(&second, "order")).await.unwrap();
        supervisor
            .request(invoke(&first, "after-recovery"))
            .await
            .unwrap();
        assert_eq!(supervisor.id, stable_id);
        assert_eq!(
            fixture.actions(),
            ["first:abort-once", "second:order", "first:after-recovery"]
        );
        assert_eq!(peer.active.lock().process.child.lock().id(), peer_pid);

        let recovered_pid = supervisor.active.lock().process.child.lock().id();
        assert!(
            supervisor
                .request(invoke(&first, "throw"))
                .await
                .unwrap_err()
                .to_string()
                .contains("ordinary handler exception")
        );
        assert_eq!(
            supervisor.active.lock().process.child.lock().id(),
            recovered_pid
        );
        supervisor
            .request(Request::RetainHandlers(vec![first.clone()]))
            .await
            .unwrap();
        supervisor.abort();
        supervisor
            .request(invoke(&first, "after-abort"))
            .await
            .unwrap();
        assert!(
            supervisor
                .request(invoke(&second, "removed"))
                .await
                .unwrap_err()
                .to_string()
                .contains("no longer registered")
        );
        let final_pid = supervisor.active.lock().process.child.lock().id();
        supervisor.stop();
        assert!(
            supervisor
                .request(invoke(&first, "unloaded"))
                .await
                .unwrap_err()
                .to_string()
                .contains("was unloaded")
        );
        tokio::time::sleep(Duration::from_millis(1_100)).await;
        assert_eq!(
            supervisor.active.lock().process.child.lock().id(),
            final_pid
        );
        assert!(
            supervisor
                .active
                .lock()
                .process
                .child
                .lock()
                .try_wait()
                .unwrap()
                .is_some()
        );
        peer.stop();
    }

    #[tokio::test]
    #[ignore = "requires a freshly built chord executable; see tests/package-isolation/README.md"]
    async fn supervisor_recovers_from_action_timeouts_and_keeps_queued_actions_once_only() {
        let fixture = Fixture::new();
        let supervisor = fixture.supervisor().await;
        let id = fixture.register(&supervisor, "first").await;
        let (hung, queued) = tokio::join!(
            supervisor.request(invoke(&id, "hang")),
            supervisor.request(invoke(&id, "queued")),
        );
        assert!(hung.unwrap_err().to_string().contains("timed out"));
        queued.unwrap();
        assert_eq!(fixture.actions(), ["first:hang", "first:queued"]);
        supervisor.stop();
    }

    #[tokio::test]
    #[ignore = "requires a freshly built chord executable; see tests/package-isolation/README.md"]
    async fn supervisor_restores_a_handler_with_exactly_what_it_first_got() {
        let fixture = Fixture::new();
        let supervisor = fixture.supervisor().await;
        let seen = fixture.0.join("seen.txt");
        let source = format!(
            r#"
import {{ appendFileSync }} from "node:fs";
export default function(...args) {{
    appendFileSync({}, Bun.inspect([this, args], {{ depth: 9 }}) + "\n---\n");
    if (args[0] === "broken") throw new Error("broken factory");
    return () => {{}};
}}
"#,
            serde_json::to_string(&seen).unwrap()
        );
        let module = fixture.0.join("js/seen.js");
        std::fs::write(&module, source).unwrap();
        let register = |args: Vec<toml::Value>, raw: serde_json::Value| {
            supervisor.request(Request::Register {
                module: module.to_string_lossy().into_owned(),
                raw,
                pathslug: "chords/dev/fixture/macos.toml".into(),
                app_id: Some("dev.fixture".into()),
                args,
            })
        };
        let raw = serde_json::json!({"name":"雪","chords":{"b":{"args":[1.5,null]},"a":"\n"}});
        // These need the TOML fallback on the way to the worker.
        let args = vec![
            toml::Value::Float(f64::NAN),
            toml::Value::Datetime("2026-10-12T14:02:17-04:00".parse().unwrap()),
            i64::MAX.into(),
        ];
        register(args, raw.clone()).await.unwrap();
        register(vec!["plain".into()], raw.clone()).await.unwrap();
        let sent = || {
            let text = std::fs::read_to_string(&seen).unwrap();
            let seen = text.split_terminator("\n---\n").map(str::to_string);
            seen.collect::<Vec<_>>()
        };
        let first = sent();
        assert_eq!(first.len(), 2);
        assert!(
            first[0].contains("雪") && first[0].contains("2026-10-12"),
            "{first:?}"
        );

        // Neither of these is registered, so a restart doesn't try them again.
        let broken = register(vec!["broken".into()], raw).await;
        assert!(broken.unwrap_err().to_string().contains("broken factory"));
        let large = register(vec![], "x".repeat(MAX_FRAME_BYTES).into()).await;
        assert!(large.unwrap_err().to_string().contains("can't send this"));

        std::fs::remove_file(&seen).unwrap();
        supervisor.abort();
        supervisor.request(Request::Ping).await.unwrap();
        assert_eq!(sent(), first);
        supervisor.stop();
    }

    fn pid(supervisor: &PackageSupervisor) -> u32 {
        supervisor.active.lock().process.child.lock().id()
    }

    fn has_exited(supervisor: &PackageSupervisor) -> bool {
        supervisor
            .active
            .lock()
            .process
            .child
            .lock()
            .try_wait()
            .unwrap()
            .is_some()
    }

    /// Waits for the worker to exit on its own, or fails after `limit`.
    async fn exited_within(supervisor: &PackageSupervisor, limit: Duration) -> bool {
        tokio::time::timeout(limit, async {
            while !has_exited(supervisor) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .is_ok()
    }

    #[tokio::test]
    #[ignore = "requires a freshly built chord executable; see tests/package-isolation/README.md"]
    async fn an_unused_worker_exits_and_starts_again_with_its_handlers() {
        let fixture = Fixture::new();
        let supervisor = fixture
            .supervisor_exiting_after(Duration::from_millis(300))
            .await;
        let first = fixture.register(&supervisor, "first").await;
        let second = fixture.register(&supervisor, "second").await;
        supervisor.request(invoke(&first, "used")).await.unwrap();
        let original = pid(&supervisor);
        assert!(
            exited_within(&supervisor, Duration::from_secs(5)).await,
            "an unused worker kept running"
        );
        assert!(supervisor.state.lock().await.retired);
        // Exiting while unused is not a failure: no backoff, and the restarter left it.
        assert_eq!(supervisor.state.lock().await.failures, 0);
        assert!(supervisor.is_running());

        // The next action starts a new worker with both factories, in order, and runs once.
        supervisor.request(invoke(&second, "order")).await.unwrap();
        assert_ne!(pid(&supervisor), original);
        assert!(!supervisor.state.lock().await.retired);
        supervisor.request(invoke(&first, "again")).await.unwrap();
        assert_eq!(
            fixture.actions(),
            ["first:used", "second:order", "first:again"]
        );
        // Each use moves the deadline, and the new worker exits again once unused.
        assert!(exited_within(&supervisor, Duration::from_secs(5)).await);
        supervisor.stop();
    }

    /// Loading starts a worker for every package with JS, to register its handlers.
    #[tokio::test]
    #[ignore = "requires a freshly built chord executable; see tests/package-isolation/README.md"]
    async fn a_worker_that_only_registered_exits_sooner_than_one_in_use() {
        let (idle, registered) = (Duration::from_secs(3), Duration::from_millis(300));
        let fixture = Fixture::new();
        let start = || fixture.spawn_supervisor(Duration::from_secs(10), idle, registered);

        let supervisor = start().await;
        let first = fixture.register(&supervisor, "first").await;
        let second = fixture.register(&supervisor, "second").await;
        assert!(
            exited_within(&supervisor, idle / 2).await,
            "a worker that only registered stayed as long as one in use"
        );
        {
            let state = supervisor.state.lock().await;
            assert!(state.retired);
            assert_eq!(state.failures, 0);
        }
        // The load that started it may end later. Dropping a handler doesn't wake it.
        supervisor
            .request(Request::RetainHandlers(vec![first.clone()]))
            .await
            .unwrap();
        assert!(has_exited(&supervisor));
        // The first chord starts it again, and from then on it stays for the whole `idle_exit`.
        supervisor.request(invoke(&first, "run")).await.unwrap();
        let error = supervisor
            .request(invoke(&second, "removed"))
            .await
            .unwrap_err();
        assert!(
            error.to_string().contains("no longer registered"),
            "{error:#}"
        );
        assert!(!exited_within(&supervisor, idle / 2).await);
        assert!(exited_within(&supervisor, idle * 2).await);
        assert_eq!(fixture.actions(), ["first:run"]);
        supervisor.stop();

        // So does Chord Mode in an app that needs it.
        let warmed = start().await;
        fixture.register(&warmed, "first").await;
        warmed.warm().await;
        assert!(!exited_within(&warmed, idle / 2).await);
        warmed.stop();

        // A handler that runs for longer than `registered_exit` finishes.
        let slow = start().await;
        let id = fixture
            .register_source(
                &slow,
                "slow",
                "export default () => async () => { await Bun.sleep(900); };",
            )
            .await;
        slow.request(invoke(&id, "run")).await.unwrap();
        assert!(!has_exited(&slow));
        slow.stop();

        // Work that a package starts as it loads, and that ends, doesn't keep it for good.
        let brief = start().await;
        fixture
            .register_source(
                &brief,
                "brief",
                "export default () => { setTimeout(() => {}, 900); return () => {}; };",
            )
            .await;
        assert!(!exited_within(&brief, idle / 2).await);
        assert!(exited_within(&brief, idle * 2).await);
        brief.stop();
    }

    #[tokio::test]
    #[ignore = "requires a freshly built chord executable; see tests/package-isolation/README.md"]
    async fn a_worker_with_work_of_its_own_stays_and_others_wake_only_when_used() {
        let idle = Duration::from_millis(300);
        let mut cases = Vec::new();
        for (name, source, stays) in [
            (
                "lifecycle",
                r#"import { onAppLaunch } from "chord"; export default () => { onAppLaunch("dev.fixture", () => {}); return () => {}; };"#,
                true,
            ),
            (
                "interval",
                "export default () => { setInterval(() => {}, 50); return () => {}; };",
                true,
            ),
            (
                "unref-interval",
                "export default () => { setInterval(() => {}, 50).unref(); return () => {}; };",
                false,
            ),
            ("quiet", "export default () => () => {};", false),
        ] {
            let fixture = Fixture::new();
            let supervisor = fixture.supervisor_exiting_after(idle).await;
            fixture.register_source(&supervisor, name, source).await;
            cases.push((name, fixture, supervisor, stays));
        }
        tokio::time::sleep(idle * 6).await;
        for (name, _, supervisor, stays) in &cases {
            assert_eq!(!has_exited(supervisor), *stays, "{name}");
        }
        for (name, _, supervisor, stays) in &cases {
            if *stays {
                continue;
            }
            // An app launching doesn't wake a worker without lifecycle callbacks.
            supervisor
                .request(Request::Lifecycle {
                    app: crate::app::desktop_app::ObservedApp {
                        pid: 123,
                        bundle_id: "dev.fixture".into(),
                    },
                    launch: true,
                })
                .await
                .unwrap();
            supervisor
                .request(Request::ReleaseSequences(vec![]))
                .await
                .unwrap();
            assert!(has_exited(supervisor), "{name} was woken");
            // Chord Mode does.
            supervisor.warm().await;
            assert!(!has_exited(supervisor), "{name} was not started again");
            supervisor.request(Request::Ping).await.unwrap();
        }
        for (_, _, supervisor, _) in &cases {
            supervisor.stop();
        }
    }
}
