use super::caps_lock_guard::CapsLockGuard;
use super::caps_remap::{self, ProcessIdentity, RemapStore, SystemMappingTable};
use super::caps_space_gap::{CapsSpaceGaps, KeyTime, milliseconds};
use super::health::{Backoff, InputHealth};
use super::secure_input::SecureInputState;
use super::tap::{TapAction, TapEvent, TapHandle};
use super::{caps_guardian, caps_hotkey, key_catcher};
use crate::app::AppHandleExt;
use crate::app::dev_lockfile_detector::DevLockfileDetector;
use crate::app::permissions::InputPermissions;
use crate::logging::log_later;
use crate::models::{
    ActivationKeys, AppKeyboardState, CapsActivation, CapturedKeyEvent, InputStamp, Key, KeyEvent,
    KeyEventAction, LeaderEvidence, ModifiersUp,
};
use crate::panic_guard::guard;
use crate::scheduling::{ThreadPriority, raise_current_thread, raise_current_thread_and_report};
use anyhow::Result;
use keycode::KeyMappingCode;
use nject::injectable;
use objc2_core_graphics::{CGEventFlags, CGEventSource, CGEventSourceStateID};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, Once, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const KEY_EVENT_QUEUE_CAPACITY: usize = 1_024;

/// How often the supervisor re-checks permissions and listener health.
pub const SUPERVISOR_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Clone, Copy)]
enum InputSource {
    Tap(InputStamp),
    Hotkey,
    /// With what the event's modifier flags show (see `ModifiersUp`).
    KeyWindow(ModifiersUp),
}

impl InputSource {
    /// What the event shows about the modifiers. A hotkey has no event of its own.
    fn modifiers_up(self) -> ModifiersUp {
        match self {
            Self::Tap(stamp) => stamp.modifiers_up,
            Self::KeyWindow(up) => up,
            Self::Hotkey => ModifiersUp::UNKNOWN,
        }
    }
}

impl TapEvent {
    /// The key this event is about, whose change it reports itself.
    fn key(&self) -> Option<Key> {
        match self {
            Self::Key(KeyEvent::Press(key) | KeyEvent::Release(key)) | Self::Repeat(key) => {
                Some(*key)
            }
            Self::CapsPressed { .. } | Self::RemappedCapsRepeat => {
                Some(Key(KeyMappingCode::CapsLock))
            }
            Self::ControlSpacePressed => Some(Key(KeyMappingCode::Space)),
            Self::NativeCapsToggle
            | Self::CapsLockChanged
            | Self::CapsLockRepeated
            | Self::Interrupted => None,
        }
    }
}

/// The singletons the event tap consults for every key, looked up once. Tauri finds
/// managed state under a process-wide mutex that every thread of the app shares, and
/// on macOS a std mutex does not lend its waiter's priority to its holder: a
/// background thread preempted inside it on a busy machine would hold up the tap
/// thread, and with it every key, until macOS gave up on the tap.
struct InputSingletons {
    keyboard: &'static AppKeyboard,
    detector: &'static DevLockfileDetector,
}

fn input_singletons(handle: &AppHandle) -> &'static InputSingletons {
    // The handle is kept for good, so the state it manages lives as long.
    static HANDLE: OnceLock<AppHandle> = OnceLock::new();
    static SINGLETONS: OnceLock<InputSingletons> = OnceLock::new();
    SINGLETONS.get_or_init(|| {
        let state = HANDLE.get_or_init(|| handle.clone()).app_state();
        InputSingletons {
            keyboard: state.keyboard(),
            detector: state.dev_lockfile_detector(),
        }
    })
}

/// How many times Chord puts its Caps mapping back within `RESTORE_WINDOW` before it
/// stops: another tool that re-applies its own mapping on every change would otherwise
/// trade writes with Chord forever.
const RESTORE_LIMIT: usize = 5;
const RESTORE_WINDOW: Duration = Duration::from_secs(10);

/// Recent restorations of the Caps mapping (see `RESTORE_LIMIT`).
#[derive(Default)]
struct RestoreBudget {
    recent: Vec<Instant>,
    exhausted_reported: bool,
}

#[derive(Debug, PartialEq)]
enum RestoreDecision {
    Restore,
    /// Over the limit; `report` is true the first time.
    GiveUp {
        report: bool,
    },
}

impl RestoreBudget {
    fn spend(&mut self, now: Instant) -> RestoreDecision {
        self.recent
            .retain(|at| now.duration_since(*at) < RESTORE_WINDOW);
        if self.recent.len() >= RESTORE_LIMIT {
            let report = !std::mem::replace(&mut self.exhausted_reported, true);
            return RestoreDecision::GiveUp { report };
        }
        self.recent.push(now);
        self.exhausted_reported = false;
        RestoreDecision::Restore
    }
}

/// What the listeners hand to the thread that runs the controller.
enum InputMessage {
    Key(CapturedKeyEvent),
    /// Ends Chord mode, in order with the keys queued before it.
    CancelChord(&'static str),
    /// Modifiers released because a key event showed them up (see `ModifiersUp`),
    /// to log on this thread rather than the listener's.
    UnseenReleases(Vec<Key>),
}

type InputQueue = SyncSender<(u64, InputMessage)>;

/// The listener threads currently owned by the supervisor.
#[derive(Default)]
pub(super) struct Listeners {
    tap: Option<TapHandle>,
    tap_backoff: Backoff,
    secure_input: SecureInputState,
}

#[injectable]
pub struct AppKeyboard {
    keyboard_state: AppKeyboardState,

    #[inject(Arc::new(InputHealth::default()))]
    health: Arc<InputHealth>,

    #[inject(Mutex::new(Listeners::default()))]
    listeners: Mutex<Listeners>,

    #[inject(CapsLockGuard::default())]
    caps_lock_guard: CapsLockGuard,

    #[inject(AtomicBool::new(false))]
    input_owner: AtomicBool,

    /// Serializes mapping installation, restoration by the watcher, and removal.
    #[inject(parking_lot::Mutex::new(()))]
    remap_update: parking_lot::Mutex<()>,

    #[inject(AtomicBool::new(false))]
    deferred_caps_change: AtomicBool,

    /// Whether this instance holds the Caps key mapping (see `caps_remap`).
    #[inject(AtomicBool::new(false))]
    holds_caps_remap: AtomicBool,

    /// When the supervisor tries again to take the Caps key after that failed.
    #[inject(parking_lot::Mutex::new(Backoff::default()))]
    caps_remap_backoff: parking_lot::Mutex<Backoff>,

    /// A tap replacement is under way (see `on_caps_event_missed_by_tap`).
    #[inject(AtomicBool::new(false))]
    tap_restart_pending: AtomicBool,

    /// The queue to the controller thread, shared by every source of key events: the
    /// tap, the hotkey fallback and the key catcher.
    #[inject(Mutex::new(None))]
    input_queue: Mutex<Option<InputQueue>>,

    /// Chord is reading the chord in progress through its own key window, because the
    /// tap cannot see it (see `key_catcher`).
    #[inject(AtomicBool::new(false))]
    catching_keys: AtomicBool,

    /// Cached for the session event tap, including remote keyboards that send only flags.
    #[inject(AtomicBool::new(false))]
    control_space_enabled: AtomicBool,

    /// How soon Space follows Caps on this person's keyboard (see `caps_space_gap`).
    #[inject(CapsSpaceGaps::default())]
    caps_space_gaps: CapsSpaceGaps,

    /// The Caps press in progress went through the tap, so its release is the tap's
    /// too. A press that arrived as a hotkey has its release left to the hotkey.
    #[inject(AtomicBool::new(false))]
    tap_has_caps_press: AtomicBool,

    #[inject(Mutex::new(RestoreBudget::default()))]
    restore_budget: Mutex<RestoreBudget>,

    handle: AppHandle,
}

impl AppKeyboard {
    pub fn state(&self) -> &AppKeyboardState {
        &self.keyboard_state
    }

    pub fn set_control_space_enabled(&self, enabled: bool) {
        self.control_space_enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn set_caps_activation(&self, activation: CapsActivation) {
        self.keyboard_state
            .physical()
            .set_caps_activation(activation);
    }

    /// The key that, pressed with Leader or during a chord, runs keys at once (see
    /// `InstantModeModifier`).
    pub fn set_instant_mode_modifier(&self, modifier: crate::models::InstantModeModifier) {
        self.keyboard_state
            .physical()
            .set_instant_mode_modifier(modifier);
    }

    pub fn set_activation_keys(&self, keys: ActivationKeys) {
        self.keyboard_state.physical().set_activation_keys(keys);
        self.reconcile_caps_remap();
        caps_hotkey::bindings_changed(&self.handle);
    }

    pub fn health(&self) -> &InputHealth {
        &self.health
    }

    /// The event tap is up. Input ownership (see `DevLockfileDetector`) is only
    /// claimed while this holds; the Caps key reaches Chord through the tap.
    pub fn input_handlers_running(&self) -> bool {
        self.health.tap_running()
    }

    /// Input ownership changed hands: put back the Caps Lock state from before
    /// Chord started, and forget every held key.
    pub fn reset_input_state(&self) {
        self.on_chord_mode_ended();
        let mut physical = self.keyboard_state.physical();
        physical.reset();
        physical.seed_modifiers(Self::held_modifier_keys());
        drop(physical);
        self.tap_has_caps_press.store(false, Ordering::SeqCst);
        self.caps_space_gaps.caps_cleared();
    }

    /// Takes or gives up the Caps key: its mapping, and the hotkey that covers for
    /// the tap under Secure Input. Only the input owner holds them, so a standby
    /// instance leaves Caps Lock alone. Called by `DevLockfileDetector`.
    pub fn set_input_owner(&self, active: bool) {
        self.input_owner.store(active, Ordering::Release);
        self.reconcile_caps_remap();
    }

    pub(super) fn owns_caps_remap(&self) -> bool {
        self.holds_caps_remap.load(Ordering::Acquire)
    }

    fn reconcile_caps_remap(&self) {
        let _update = self.remap_update.lock();
        let owner = self.input_owner.load(Ordering::Acquire);
        let physical = self.keyboard_state.physical();
        // Carbon must see the matching up even if the catcher lost focus early.
        let outstanding_space = caps_hotkey::space_press_taken();
        let wanted = owner && (physical.needs_caps_remap() || outstanding_space);
        self.deferred_caps_change.store(
            owner && (physical.caps_change_deferred() || outstanding_space),
            Ordering::Release,
        );
        drop(physical);
        if wanted == self.owns_caps_remap() {
            self.caps_remap_backoff.lock().succeeded();
            return;
        }
        if wanted {
            let installed = self.install_caps_remap();
            let mut backoff = self.caps_remap_backoff.lock();
            if self.owns_caps_remap() {
                backoff.succeeded();
                if let Err(error) = installed {
                    log::error!("Failed to take over the Caps key on every keyboard: {error:#}");
                }
            } else if let Err(error) = installed {
                let delay = backoff.failed(Instant::now());
                log::error!("Failed to take over the Caps key (retrying in {delay:?}): {error:#}");
            }
        } else {
            self.release_caps_remap();
        }
        let handle = self.handle.clone();
        if let Err(error) = self.handle.run_on_main_thread(move || {
            let registered = handle.app_state().keyboard().owns_caps_remap();
            if let Err(error) = caps_hotkey::set_registered(&handle, registered) {
                log::warn!("Failed to update the Caps hotkey fallback: {error:#}");
            }
        }) {
            log::warn!("Failed to schedule the Caps hotkey fallback update: {error:#}");
        }
    }

    fn caps_remap_retry_due(&self) -> bool {
        let backoff = self.caps_remap_backoff.lock();
        backoff.failures() > 0 && backoff.ready(Instant::now())
    }

    /// Chord is exiting: restore Caps Lock and give the key back to macOS.
    pub fn release_input(&self) {
        self.on_chord_mode_ended();
        self.set_input_owner(false);
        if let Some(summary) = self.caps_space_gaps.summary() {
            log::info!("Caps+Space gaps this run: {summary}");
        }
    }

    fn caps_remap_store(&self) -> Result<RemapStore> {
        // Shared by every channel, like the input lease, so one guardian sees any holder.
        let directory = self
            .handle
            .path()
            .local_data_dir()?
            .join("com.leonsilicon.chord/caps-remap-v1");
        Ok(RemapStore::new(directory.join("state.json")))
    }

    fn install_caps_remap(&self) -> Result<()> {
        let store = self.caps_remap_store()?;
        // Tried again with each install: what made it fail can also have made the install fail.
        static GUARDED: AtomicBool = AtomicBool::new(false);
        if !GUARDED.load(Ordering::Acquire) {
            let identifier = &self.handle.config().identifier;
            match caps_guardian::ensure_registered(identifier, store.path()) {
                Ok(()) => GUARDED.store(true, Ordering::Release),
                Err(error) => log::error!(
                    "Failed to register the Caps guardian; a crash would leave Caps Lock remapped: {error:#}"
                ),
            }
        }
        static WATCHER: Once = Once::new();
        WATCHER.call_once(|| {
            // Before the first install, so no change to the table goes unseen.
            static HANDLE: OnceLock<AppHandle> = OnceLock::new();
            let _ = HANDLE.set(self.handle.clone());
            let watching = caps_remap::watch_system_table(|| {
                if let Some(handle) = HANDLE.get() {
                    handle.app_state().keyboard().on_mapping_table_changed();
                }
            });
            if let Err(error) = watching {
                log::error!(
                    "Failed to watch the Caps key mapping; one removed by another app is only noticed at the next Caps press: {error:#}"
                );
            }
        });
        let installed = store.install(&SystemMappingTable, ProcessIdentity::current()?);
        // Held as soon as one keyboard has it, even if another refused: its Caps key sends F20
        // now, which does nothing unless Chord reads it. Exiting then gives it back.
        if installed.is_err() && !caps_remap::is_mapped_anywhere(&SystemMappingTable)? {
            return installed;
        }
        let newly_held = !self.holds_caps_remap.swap(true, Ordering::SeqCst);
        installed?;
        // Read back from the keyboards themselves: what was written is only worth
        // what they report.
        let missing = caps_remap::tables_without_chord_mapping(&SystemMappingTable)?;
        anyhow::ensure!(
            missing.is_empty(),
            "macOS accepted the Caps key mapping but it is not in effect on {}",
            missing.join(", ")
        );
        if newly_held {
            log::info!("Took over the Caps key (mapped to F20 while Chord owns input)");
        }
        Ok(())
    }

    fn release_caps_remap(&self) {
        if !self.holds_caps_remap.swap(false, Ordering::SeqCst) {
            return;
        }
        let released = self.caps_remap_store().and_then(|store| {
            store.uninstall(&SystemMappingTable, Some(ProcessIdentity::current()?))
        });
        match released {
            Ok(_) => log::info!("Gave the Caps key back to macOS"),
            Err(error) => log::error!("Failed to remove the Caps key mapping: {error:#}"),
        }
    }

    /// macOS toggled Caps Lock itself, so something removed Chord's mapping and the
    /// change notification has not put it back yet. The toggle stands, like any tap.
    fn on_native_caps_toggle(&self) {
        self.restore_caps_remap("macOS toggled Caps Lock itself");
    }

    /// Some process wrote the key mapping table (UTM's "Caps Lock as key" cleanup
    /// clears it, for one). Called on the main thread, for Chord's own writes too.
    fn on_mapping_table_changed(&self) {
        self.restore_caps_remap("another app changed the key mapping table");
    }

    /// Puts Chord's Caps mapping back if this instance holds it and any keyboard has
    /// lost it. Reads the tables and takes the state lock, so the work happens on its
    /// own thread.
    fn restore_caps_remap(&self, noticed: &'static str) {
        if !self.holds_caps_remap.load(Ordering::SeqCst) {
            return;
        }
        let handle = self.handle.clone();
        let spawned = std::thread::Builder::new()
            .name("chord-caps-remap".into())
            .spawn(move || {
                // Until the mapping is back, a Caps press toggles Caps Lock instead.
                raise_current_thread(ThreadPriority::Interactive);
                let keyboard = handle.app_state().keyboard();
                let _update = keyboard.remap_update.lock();
                if !keyboard.owns_caps_remap() || !keyboard.input_owner.load(Ordering::Acquire)
                    || !keyboard.state().physical().needs_caps_remap() {
                    return;
                }
                let missing = match caps_remap::tables_without_chord_mapping(&SystemMappingTable)
                {
                    Ok(missing) if missing.is_empty() => return,
                    Ok(missing) => missing.join(", "),
                    Err(error) => {
                        log::error!("Failed to read the Caps key mapping: {error:#}");
                        return;
                    }
                };
                let decision = keyboard
                    .restore_budget
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .spend(Instant::now());
                match decision {
                    RestoreDecision::Restore => {}
                    RestoreDecision::GiveUp { report } => {
                        if report {
                            log::error!(
                                "Another app keeps replacing Chord's Caps key mapping ({RESTORE_LIMIT} times in {RESTORE_WINDOW:?}); leaving it until that stops. Caps+Space cannot start Chord meanwhile"
                            );
                        }
                        return;
                    }
                }
                log::warn!(
                    "The Caps key mapping was removed from {missing} by another app ({noticed}). Restoring it"
                );
                if let Err(error) = keyboard.install_caps_remap() {
                    log::error!("Failed to restore the Caps key mapping: {error:#}");
                }
            });
        if let Err(error) = spawned {
            log::error!("Failed to restore the Caps key mapping: {error:#}");
        }
    }

    /// A gesture using Caps started normal mode, from idle or from insert mode.
    /// Caps Lock stays off while normal mode is active. Called by the controller.
    pub fn on_normal_mode_started(&self, keys: ActivationKeys, before_timed_press: Option<bool>) {
        if !crate::models::uses_caps(keys) {
            return;
        }
        let current = Self::get_caps_lock()
            .inspect_err(|error| log::warn!("Failed to read the Caps Lock toggle: {error:#}"))
            .unwrap_or(false);
        let enabled = self
            .caps_lock_guard
            .normal_mode_started(current, before_timed_press);
        Self::apply_caps_lock(enabled);
    }

    /// Chord ended: put back the Caps Lock toggle from before it started.
    /// Called by the controller.
    pub fn on_chord_mode_ended(&self) {
        if let Some(enabled) = self.caps_lock_guard.chord_ended() {
            Self::apply_caps_lock(enabled);
        }
        self.stop_catching_keys();
    }

    fn apply_caps_lock(enabled: bool) {
        log::debug!("Setting Caps Lock to {enabled}");
        if let Err(error) = Self::set_caps_lock(enabled) {
            log::warn!("Failed to set the Caps Lock toggle: {error:#}");
        }
    }

    /// Starts the supervisor thread that owns listener registration for the
    /// lifetime of the process. Permissions are polled here as well, so a
    /// grant made in System Settings is picked up without the settings UI.
    pub(super) fn start_supervisor(&self) -> Result<()> {
        let handle = self.handle.clone();
        std::thread::Builder::new()
            .name("chord-input-supervisor".into())
            .spawn(move || {
                // Brings keyboard capture back when it is lost.
                raise_current_thread(ThreadPriority::Interactive);
                let mut permissions_error_reported = false;
                loop {
                    // Without this thread a lost tap would never come back.
                    guard("Checking the keyboard listeners", || {
                        let state = handle.app_state();
                        let permissions = match state.permissions().refresh_if_changed() {
                            Ok(permissions) => {
                                permissions_error_reported = false;
                                permissions
                            }
                            Err(error) => {
                                if !permissions_error_reported {
                                    permissions_error_reported = true;
                                    log::error!("Failed to refresh input permissions: {error:#}");
                                }
                                InputPermissions::UNAVAILABLE
                            }
                        };
                        state
                            .keyboard()
                            .reconcile_listeners(permissions, Instant::now());
                        state.keyboard().check_secure_input();
                        if state
                            .keyboard()
                            .deferred_caps_change
                            .load(Ordering::Acquire)
                            || state.keyboard().caps_remap_retry_due()
                        {
                            state.keyboard().reconcile_caps_remap();
                        }
                    });
                    std::thread::sleep(SUPERVISOR_INTERVAL);
                }
            })?;
        Ok(())
    }

    fn listeners(&self) -> MutexGuard<'_, Listeners> {
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Brings the listeners in line with the granted permissions, restarting
    /// anything that died. All non-granted results fail closed.
    pub(super) fn reconcile_listeners(&self, permissions: InputPermissions, now: Instant) {
        let mut listeners = self.listeners();
        self.reconcile_tap(&mut listeners, permissions.accessibility, now);
    }

    fn reconcile_tap(&self, listeners: &mut Listeners, accessibility: bool, now: Instant) {
        if listeners.tap.as_ref().is_some_and(TapHandle::is_finished) {
            log::error!("Keyboard event tap thread exited unexpectedly; scheduling a restart");
            if let Some(tap) = listeners.tap.take() {
                tap.stop();
            }
            listeners.tap_backoff.failed(now);
        }
        if !accessibility {
            if let Some(tap) = listeners.tap.take() {
                log::warn!(
                    "Accessibility check no longer reports granted; stopping the keyboard event tap"
                );
                tap.stop();
            }
            return;
        }
        if listeners.tap.is_some() || !listeners.tap_backoff.ready(now) {
            return;
        }
        self.start_tap(listeners, now);
    }

    fn start_tap(&self, listeners: &mut Listeners, now: Instant) {
        match self.spawn_tap() {
            Ok(tap) => {
                if listeners.tap_backoff.failures() > 0 {
                    log::info!(
                        "Keyboard event tap recovered after {} failed attempt(s)",
                        listeners.tap_backoff.failures()
                    );
                }
                listeners.tap_backoff.succeeded();
                listeners.tap = Some(tap);
            }
            Err(error) => {
                let delay = listeners.tap_backoff.failed(now);
                log::error!(
                    "Failed to start the keyboard event tap (retrying in {delay:?}): {error:#}"
                );
            }
        }
    }

    fn check_secure_input(&self) {
        let current = SecureInputState::current();
        let mut listeners = self.listeners();
        if listeners.secure_input == current {
            return;
        }
        match &current {
            SecureInputState::Disabled => {
                log::warn!("Secure Input is disabled again; the event tap sees every key")
            }
            enabled => log::warn!(
                "Secure Input is {}; macOS hides ordinary keys from the event tap",
                enabled.describe()
            ),
        }
        let turned_on = listeners.secure_input == SecureInputState::Disabled;
        listeners.secure_input = current;
        drop(listeners);
        if turned_on && !self.catching_keys.load(Ordering::SeqCst) {
            // The tap can no longer observe releases, including a custom Leader's.
            if self.tap_has_caps_press.swap(false, Ordering::SeqCst) {
                self.ingest_as_owner(
                    TapEvent::Key(KeyEvent::Release(Key(KeyMappingCode::CapsLock))),
                    InputSource::Hotkey,
                );
            }
            self.cancel_chord("Secure Input was enabled during the chord");
        }
    }

    /// The queue to the thread that runs the controller, started on first use. Keeping
    /// listener callbacks minimal: controller work runs there instead.
    fn input_queue(&self) -> Result<InputQueue> {
        let mut queue = self
            .input_queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(queue) = queue.as_ref() {
            return Ok(queue.clone());
        }
        let (tx, rx) = sync_channel::<(u64, InputMessage)>(KEY_EVENT_QUEUE_CAPACITY);
        let handle = self.handle.clone();
        std::thread::Builder::new()
            .name("chord-key-events".into())
            .spawn(move || {
                // Decides the mode, shows the panel and starts the chord: what the
                // person watches happen as they press each key.
                raise_current_thread_and_report(ThreadPriority::Interactive);
                while let Ok((generation, message)) = rx.recv() {
                    let state = handle.app_state();
                    let handle_message = || {
                        if state.keyboard().state().physical().recover_queue(&rx) {
                            state
                                .dev_lockfile_detector()
                                .with_input_generation(generation, || {
                                    let _ = state.app_controller().set_idle_mode();
                                });
                            return;
                        }
                        state.dev_lockfile_detector().with_input_generation(
                            generation,
                            || match message {
                                InputMessage::Key(event) => {
                                    // In order with the controller, which decides the mode.
                                    state.keyboard().handle_caps_event(&event.event);
                                    if let Err(error) = state.app_controller().handle_key_event(&event)
                                    {
                                        log::error!("Failed to handle key event: {error:#}");
                                    }
                                    let chord = state.app_controller().app_mode().is_chord();
                                    let inserting = event.may_edit_quote
                                        && chord
                                        && state.chord_mode_manager().input_manager.is_inserting();
                                    state
                                        .keyboard()
                                        .state()
                                        .physical()
                                        .processed(&event, chord, inserting);
                                }
                                InputMessage::UnseenReleases(keys) => {
                                    let keys: Vec<_> = keys.iter().map(ToString::to_string).collect();
                                    log::warn!(
                                        "Chord still had {} held, but the next key event showed it up: a release Chord never received. Released it before reading that key",
                                        keys.join(", ")
                                    );
                                }
                                InputMessage::CancelChord(reason) => {
                                    if !state.app_controller().app_mode().is_chord() {
                                        return;
                                    }
                                    log::warn!("Ending the chord in progress: {reason}");
                                    if let Err(error) = state.app_controller().set_idle_mode() {
                                        log::error!("Failed to end the chord: {error:#}");
                                    }
                                }
                            },
                        );
                    };
                    // Without this thread Chord would take the keys of a chord and never
                    // act on them.
                    if guard("Handling a key", handle_message).is_none() {
                        guard("Ending the chord", || {
                            let _ = state.app_controller().set_idle_mode();
                        });
                    }
                }
            })?;
        *queue = Some(tx.clone());
        Ok(tx)
    }

    /// Takes one key event from any listener: updates the tracked keyboard state,
    /// decides whether the event reaches other applications, and queues it for the
    /// controller. `caps_lock_on` comes with a Caps press: the lock state before it.
    /// `event_ns` is the event's own timestamp, from the listeners that have one.
    /// Runs on the listener threads, so it must stay cheap.
    fn ingest(
        &self,
        queue: &InputQueue,
        generation: u64,
        event: TapEvent,
        source: InputSource,
    ) -> KeyEventAction {
        let control_space = event == TapEvent::ControlSpacePressed
            && self.control_space_enabled.load(Ordering::Relaxed);
        let (event, repeat, caps_lock_on) = match event {
            TapEvent::ControlSpacePressed => {
                (KeyEvent::Press(Key(KeyMappingCode::Space)), false, None)
            }
            TapEvent::Key(event) => (event, false, None),
            TapEvent::Repeat(key) => (KeyEvent::Press(key), true, None),
            TapEvent::CapsPressed { caps_lock_on } => (
                KeyEvent::Press(Key(KeyMappingCode::CapsLock)),
                false,
                Some(caps_lock_on),
            ),
            _ => return KeyEventAction::Consume,
        };
        let caps_released = event == KeyEvent::Release(Key(KeyMappingCode::CapsLock));
        let is_space_press = event == KeyEvent::Press(Key(KeyMappingCode::Space));
        let time = match source {
            InputSource::Tap(stamp) => KeyTime {
                event_ns: stamp.event_ns,
                arrived: stamp.arrived,
            },
            _ => KeyTime {
                event_ns: None,
                arrived: Instant::now(),
            },
        };
        let mut physical = self.keyboard_state.physical();
        if matches!(source, InputSource::Hotkey)
            && is_space_press
            && !physical.wants_fallback_space()
        {
            // A registration left over from a blind Caps press or a settings change.
            return KeyEventAction::Forward;
        }
        let evidence = if control_space {
            LeaderEvidence::ControlSpace
        } else if matches!(source, InputSource::Hotkey) && caps_lock_on.is_some() {
            LeaderEvidence::BlindCaps
        } else {
            LeaderEvidence::PhysicalKeys
        };
        let (action, input) = match source {
            InputSource::Tap(stamp) => {
                physical.capture_with_stamp(event, repeat, caps_lock_on, evidence, stamp)
            }
            _ => physical.capture_with_leader(event, repeat, caps_lock_on, evidence),
        };
        let activated = input
            .as_ref()
            .is_some_and(CapturedKeyEvent::activates_chord_mode);
        let default_activation = activated
            && input
                .as_ref()
                .is_some_and(|event| event.activation_keys == ActivationKeys::default());
        let queued = input
            .is_some_and(|input| physical.enqueue(queue, (generation, InputMessage::Key(input))));
        // Mark the catcher before releasing the lock that admits the queue consumer.
        let show_catcher = queued
            && activated
            && matches!(source, InputSource::Hotkey)
            && !self.catching_keys.swap(true, Ordering::SeqCst);
        drop(physical);
        if let Some(caps_lock_on) = caps_lock_on {
            if caps_lock_on {
                self.caps_space_gaps.caps_cleared();
            } else {
                self.caps_space_gaps.caps_pressed(time);
            }
        }
        if default_activation && !control_space {
            self.note_caps_space_gap(time);
        }
        if caps_released {
            self.caps_space_gaps.caps_cleared();
            caps_hotkey::caps_released(&self.handle);
        }
        if show_catcher && self.is_catching_keys() {
            if let Err(error) = key_catcher::show(&self.handle) {
                log::error!("Could not take the keyboard for the chord: {error:#}");
                let mut physical = self.keyboard_state.physical();
                physical.interrupt(caps_hotkey::blind_caps_held());
                physical.enqueue(
                    queue,
                    (
                        generation,
                        InputMessage::CancelChord("the key window could not take the keyboard"),
                    ),
                );
            }
        }
        action
    }

    /// Space started Chord: records how soon after Caps it came. A new shortest gap
    /// and a summary now and then go to the log; the rest would crowd it out.
    fn note_caps_space_gap(&self, at: KeyTime) {
        let Some(gap) = self.caps_space_gaps.space_followed(at) else {
            return;
        };
        let (space_after, arrival) = (milliseconds(gap.gap), milliseconds(gap.arrival_gap));
        log::debug!("Caps+Space: Space followed Caps by {space_after} (arrived {arrival} apart)");
        if !gap.shortest_so_far && !gap.summary_due {
            return;
        }
        let summary = self.caps_space_gaps.summary().unwrap_or_default();
        if gap.shortest_so_far {
            log_later(
                log::Level::Info,
                format!(
                    "Caps+Space: Space followed Caps by {space_after} (arrived {arrival} apart), the shortest so far; {summary}"
                ),
            );
        } else {
            log_later(
                log::Level::Info,
                format!("Caps+Space gaps so far: {summary}"),
            );
        }
    }

    /// Like `ingest`, for the listeners that are not under the event tap's deadline.
    /// Returns `None` when this instance does not own input.
    fn ingest_as_owner(&self, event: TapEvent, source: InputSource) -> Option<KeyEventAction> {
        let queue = self
            .input_queue()
            .inspect_err(|error| log::error!("Failed to start the key event queue: {error:#}"))
            .ok()?;
        self.handle
            .app_state()
            .dev_lockfile_detector()
            .with_input_owner(|generation| {
                self.release_unseen_modifiers(&queue, generation, source, event.key());
                self.ingest(&queue, generation, event, source)
            })
    }

    /// Before an event is read: releases the modifiers it shows up that Chord still has
    /// as held, having never received their release (see `ModifiersUp`). They reach the
    /// controller ahead of the event, so neither the event nor any key after it is read
    /// with a modifier that is no longer down. Runs on the listener threads.
    fn release_unseen_modifiers(
        &self,
        queue: &InputQueue,
        generation: u64,
        source: InputSource,
        event_key: Option<Key>,
    ) {
        let mut physical = self.keyboard_state.physical();
        let released = physical.release_unseen_modifiers(source.modifiers_up(), event_key);
        if released.keys.is_empty() {
            return;
        }
        physical.enqueue(
            queue,
            (generation, InputMessage::UnseenReleases(released.keys)),
        );
        for input in released.inputs {
            physical.enqueue(queue, (generation, InputMessage::Key(input)));
        }
    }

    /// Ends the chord in progress, in order with the keys already queued.
    fn cancel_chord(&self, reason: &'static str) {
        let Ok(queue) = self.input_queue() else {
            return;
        };
        let detector = self.handle.app_state().dev_lockfile_detector();
        detector.with_input_owner(|generation| {
            let mut physical = self.keyboard_state.physical();
            physical.interrupt(caps_hotkey::blind_caps_held());
            physical.enqueue(&queue, (generation, InputMessage::CancelChord(reason)));
        });
    }

    /// Creates the tap, which feeds the controller queue.
    fn spawn_tap(&self) -> Result<TapHandle> {
        let queue = self.input_queue()?;
        // Nothing in here may wait on a lock another thread can be preempted in.
        let InputSingletons {
            keyboard, detector, ..
        } = input_singletons(&self.handle);
        let sink = move |event: TapEvent, stamp: InputStamp| -> TapAction {
            detector
                .with_input_owner(|generation| {
                    // Every event, including the ones handled below without the
                    // controller: macOS can report a modifier's release on any of them.
                    keyboard.release_unseen_modifiers(
                        &queue,
                        generation,
                        InputSource::Tap(stamp),
                        event.key(),
                    );
                    match event {
                        // A key that went down as a hotkey must come up as one: macOS
                        // keeps a hotkey pressed until it sees the release, and reports
                        // no further press of it. This happens when Secure Input ends
                        // between the two, as it does when the app that held it loses
                        // the keyboard to Chord's key window.
                        TapEvent::Key(KeyEvent::Release(Key(KeyMappingCode::CapsLock)))
                            if !keyboard.tap_has_caps_press.swap(false, Ordering::SeqCst) =>
                        {
                            return TapAction::Forward;
                        }
                        TapEvent::Key(KeyEvent::Release(Key(KeyMappingCode::Space)))
                            if caps_hotkey::space_press_taken() =>
                        {
                            return TapAction::Forward;
                        }
                        TapEvent::CapsPressed { .. } => {
                            keyboard.tap_has_caps_press.store(true, Ordering::SeqCst);
                        }
                        TapEvent::Key(_) | TapEvent::Repeat(_) | TapEvent::ControlSpacePressed => {}
                        TapEvent::RemappedCapsRepeat => return TapAction::Consume,
                        TapEvent::NativeCapsToggle => {
                            keyboard.state().physical().caps_toggled(stamp);
                            if stamp.source_pid == 0 {
                                keyboard.on_native_caps_toggle();
                            }
                            return TapAction::Forward;
                        }
                        // Only the input owner rewrites, so two instances never both do.
                        TapEvent::CapsLockChanged => return TapAction::ForwardAsCapsLockKey,
                        TapEvent::CapsLockRepeated => return TapAction::Consume,
                        TapEvent::Interrupted => {
                            keyboard.tap_has_caps_press.store(false, Ordering::SeqCst);
                            let mut physical = keyboard.keyboard_state.physical();
                            physical.interrupt(caps_hotkey::blind_caps_held());
                            physical.seed_modifiers(Self::held_modifier_keys());
                            physical.enqueue(
                                &queue,
                                (
                                    generation,
                                    InputMessage::CancelChord(
                                        "macOS stopped the keyboard event tap for a moment",
                                    ),
                                ),
                            );
                            return TapAction::Forward;
                        }
                    };
                    keyboard
                        .ingest(&queue, generation, event, InputSource::Tap(stamp))
                        .into()
                })
                .unwrap_or(TapAction::Forward)
        };
        TapHandle::spawn(
            self.health.clone(),
            &keyboard.holds_caps_remap,
            Box::new(sink),
        )
    }

    pub fn emit_caps_lock() -> Result<()> {
        super::caps_lock::toggle()
    }

    pub fn set_caps_lock_off() -> Result<()> {
        Self::set_caps_lock(false)
    }

    pub fn set_caps_lock(enabled: bool) -> Result<()> {
        super::caps_lock::set(enabled)
    }

    pub fn get_caps_lock() -> Result<bool> {
        super::caps_lock::get()
    }

    /// Applies Caps Lock for a Caps press or release, in order with the controller.
    /// See `CapsLockGuard` for the rules.
    fn handle_caps_event(&self, event: &KeyEvent) {
        match event {
            KeyEvent::Press(Key(KeyMappingCode::CapsLock)) => {
                let state = self.handle.app_state();
                let in_normal_mode = state.app_controller().app_mode().is_chord()
                    && !state.chord_mode_manager().input_manager.is_inserting();
                let current = match Self::get_caps_lock() {
                    Ok(current) => current,
                    Err(error) => {
                        log::warn!("Failed to read the Caps Lock toggle: {error:#}");
                        return;
                    }
                };
                if let Some(enabled) = self.caps_lock_guard.pressed(current, in_normal_mode) {
                    Self::apply_caps_lock(enabled);
                }
            }
            KeyEvent::Release(Key(KeyMappingCode::CapsLock)) => {
                if let Some(enabled) = self.caps_lock_guard.released() {
                    Self::apply_caps_lock(enabled);
                }
            }
            _ => {}
        }
    }

    /// A Caps press or release that got past the tap, delivered by the hotkey
    /// fallback instead. The tap swallows the key whenever it receives it, so the
    /// hotkey doubles as a witness: `tap_received` is false when the tap never got
    /// this event. `late` is how long the key took to get here. Called on the main
    /// thread.
    pub(super) fn handle_unseen_caps_event(
        &self,
        event: KeyEvent,
        tap_received: bool,
        late: Duration,
    ) {
        let pressed = matches!(event, KeyEvent::Press(_));
        if pressed {
            // This press is the hotkey's, and so is its release.
            self.tap_has_caps_press.store(false, Ordering::SeqCst);
        }
        // The lock state before the press, as on the event the tap would have seen.
        let event = if pressed {
            TapEvent::CapsPressed {
                caps_lock_on: Self::caps_lock_flag(),
            }
        } else {
            TapEvent::Key(event)
        };
        self.ingest_as_owner(event, InputSource::Hotkey);
        // Under Secure Input macOS hides every key from the tap, and the hotkey
        // fallback takes over; that is no fault of the tap.
        if tap_received || SecureInputState::current() != SecureInputState::Disabled {
            return;
        }
        self.on_caps_event_missed_by_tap(late);
    }

    /// The modifier keys held right now, by the keyboard's own flags. They include
    /// keys Chord consumed and stay correct under Secure Input.
    pub fn held_modifier_keys() -> Vec<Key> {
        super::tap::held_modifier_keys(
            CGEventSource::flags_state(CGEventSourceStateID::HIDSystemState).bits(),
        )
    }

    /// Whether the keyboard reports Caps Lock as on. Unlike the key-state query, the
    /// modifier flags stay correct under Secure Input.
    fn caps_lock_flag() -> bool {
        CGEventSource::flags_state(CGEventSourceStateID::HIDSystemState)
            .contains(CGEventFlags::MaskAlphaShift)
    }

    /// The tap is registered but did not receive the Caps key, with Secure Input off.
    /// Either macOS disabled it, or it is dead in a way macOS does not report (it
    /// still reads as enabled). Replace it either way.
    fn on_caps_event_missed_by_tap(&self, late: Duration) {
        if self.tap_restart_pending.swap(true, Ordering::SeqCst) {
            return;
        }
        log::error!(
            "The keyboard event tap did not receive the Caps key although Secure Input is off (macOS reports the tap {}; the key reached Chord {late:?} after it was pressed); replacing the tap",
            if self.health.tap_enabled() {
                "enabled"
            } else {
                "disabled"
            }
        );
        let handle = self.handle.clone();
        let spawned = std::thread::Builder::new()
            .name("chord-tap-restart".into())
            .spawn(move || {
                // Chord misses keys until the tap is replaced.
                raise_current_thread(ThreadPriority::Interactive);
                let keyboard = handle.app_state().keyboard();
                keyboard.restart_tap(Instant::now());
                keyboard.tap_restart_pending.store(false, Ordering::SeqCst);
            });
        if let Err(error) = spawned {
            self.tap_restart_pending.store(false, Ordering::SeqCst);
            log::error!("Failed to replace the keyboard event tap: {error:#}");
        }
    }

    /// Space went down while the hotkey fallback had it registered: the tap is blind
    /// and Caps is held. Returns whether the press is Chord's; otherwise the caller
    /// gives it back to the focused app. Called on the main thread.
    pub(super) fn handle_unseen_space_press(&self) -> bool {
        self.ingest_as_owner(
            TapEvent::Key(KeyEvent::Press(Key(KeyMappingCode::Space))),
            InputSource::Hotkey,
        ) == Some(KeyEventAction::Consume)
    }

    /// The Space press Chord took through the hotkey fallback ended. Called on the
    /// main thread.
    pub(super) fn handle_unseen_space_release(&self) {
        // The controller ends the chord, or keeps it for insert mode, in order with
        // the keys before this one; the keyboard goes back when it does.
        self.ingest_as_owner(
            TapEvent::Key(KeyEvent::Release(Key(KeyMappingCode::Space))),
            InputSource::Hotkey,
        );
    }

    /// A key that reached Chord's key window (see `key_catcher`). Called on the main
    /// thread.
    pub(super) fn handle_caught_event(
        &self,
        event: TapEvent,
        modifiers_up: ModifiersUp,
    ) -> KeyEventAction {
        self.ingest_as_owner(event, InputSource::KeyWindow(modifiers_up))
            .unwrap_or(KeyEventAction::Forward)
    }

    /// The key window lost the keyboard to another window while a chord was being
    /// read through it. Called on the main thread.
    pub(super) fn on_key_catcher_lost_focus(&self) {
        self.cancel_chord("another window took the keyboard from Chord");
    }

    /// Whether Chord is reading the chord in progress through its own key window.
    pub fn is_catching_keys(&self) -> bool {
        self.catching_keys.load(Ordering::SeqCst)
    }

    /// Gives the keyboard back to the app that had it. Safe from any thread, and when
    /// nothing was taken.
    fn stop_catching_keys(&self) {
        if self.catching_keys.swap(false, Ordering::SeqCst) {
            self.keyboard_state.physical().forget_ordinary_keys();
            if objc2_foundation::MainThreadMarker::new().is_some() {
                key_catcher::hide();
            } else {
                let handle = self.handle.clone();
                if let Err(error) = self.handle.run_on_main_thread(move || {
                    if !handle.app_state().keyboard().is_catching_keys() {
                        key_catcher::hide();
                    }
                }) {
                    log::error!("Failed to give the keyboard back after the chord: {error:#}");
                }
            }
        }
        caps_hotkey::bindings_changed(&self.handle);
    }

    /// Replaces a running tap with a new one. Without a tap there is nothing to
    /// replace: the supervisor starts one as soon as permissions allow.
    fn restart_tap(&self, now: Instant) {
        let mut listeners = self.listeners();
        let Some(tap) = listeners.tap.take() else {
            return;
        };
        // Input ownership follows the tap; the swap must not look like losing it.
        self.health.set_tap_restarting(true);
        tap.stop();
        self.start_tap(&mut listeners, now);
        self.health.set_tap_restarting(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restoring_stops_when_another_app_keeps_undoing_it() {
        let mut budget = RestoreBudget::default();
        let start = Instant::now();
        for _ in 0..RESTORE_LIMIT {
            assert_eq!(budget.spend(start), RestoreDecision::Restore);
        }
        // Reported once, however long the other app keeps at it.
        assert_eq!(
            budget.spend(start),
            RestoreDecision::GiveUp { report: true }
        );
        assert_eq!(
            budget.spend(start + Duration::from_secs(1)),
            RestoreDecision::GiveUp { report: false }
        );
        // Once the window has passed, Chord tries again.
        let later = start + RESTORE_WINDOW;
        assert_eq!(budget.spend(later), RestoreDecision::Restore);
        for _ in 1..RESTORE_LIMIT {
            assert_eq!(budget.spend(later), RestoreDecision::Restore);
        }
        assert_eq!(
            budget.spend(later),
            RestoreDecision::GiveUp { report: true }
        );
    }
}
