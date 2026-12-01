//! How soon macOS runs Chord's threads when the machine is busy.
//!
//! macOS decides this in three layers, and each one can undo the layer below it. All
//! of the numbers here were measured on macOS 27.2 (12-core M2 Max) by reading the
//! priority the kernel granted to threads that had asked for each class.
//!
//! 1. How the process was started. Opened as an application, a thread gets what it
//!    asks for: 46 for user-interactive, 37 for user-initiated, 31 by default. Started
//!    by a launch agent, which is how Start at Login ran Chord, every thread is capped
//!    at 20, below ordinary work at 31. `login_launch` avoids that.
//! 2. App Nap. An application with a Dock icon and no window on screen is throttled
//!    after about half a minute: every thread drops to 4, real-time ones included.
//!    [`stay_responsive_in_background`] opts out.
//! 3. The thread's own class, set with [`raise_current_thread`].
//!
//! What a class is worth under load, as how late a sleeping thread woke (99th
//! percentile, then worst, of 600 wake-ups): against 24 busy default-priority threads,
//! a thread at 20 woke 7.9 ms / 8.1 ms late, a default one 0.7 ms / 7.7 ms, and
//! user-initiated, user-interactive and real-time ones at most 0.04 ms. Against 16
//! busy user-interactive threads, a user-interactive thread woke 4.1 ms / 8.4 ms late
//! and a real-time one 0.009 ms / 0.012 ms.
//!
//! A process Chord starts itself is capped at 31 whatever its threads ask for, until
//! it has an application's role. Creating an `NSApplication` gives it one; a package
//! worker, which has no `NSApplication` unless its package makes one, takes the same
//! role with [`take_application_role`]. A thread does not pass its class on to the
//! threads it creates.
//!
//! Nor does a process pass its role on: whatever Chord or a worker starts (the `sh` of
//! a shell chord, the `open` a package runs) is again capped at 31, level with every
//! batch job on the machine, however urgent the chord. [`give_application_role`] gives
//! such a child the role, and [`give_children_application_role`] does it for every
//! child a worker starts. The role survives `exec`, so `sh -c 'open -a Finder'` keeps
//! it, but a child's own children start without it.

// Only macOS has anything to do here.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::sync::atomic::{AtomicBool, Ordering};

/// How urgent a thread's work is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadPriority {
    /// For a thread macOS itself waits on, whose every wake-up is a few microseconds
    /// of work: it runs ahead of everything else on the machine. A thread that
    /// computes for long must not use it.
    RealTime,
    /// Work the person is watching happen: deciding what a key does, showing the panel.
    Interactive,
    /// Work the person asked for and is waiting on: a package's handler.
    Initiated,
}

impl ThreadPriority {
    /// The lowest priority macOS grants this class to a process it is not holding
    /// back. A process started from a terminal, as a development build is, gets 37
    /// for user-interactive too.
    fn granted_at_least(self) -> i32 {
        match self {
            Self::RealTime => 96,
            Self::Interactive | Self::Initiated => 37,
        }
    }
}

/// Raises the calling thread's priority. A failure leaves the thread as it was and is
/// logged: Chord still works, only slower when the machine is busy.
pub fn raise_current_thread(priority: ThreadPriority) {
    #[cfg(target_os = "macos")]
    macos::raise_current_thread(priority);
    #[cfg(not(target_os = "macos"))]
    let _ = priority;
}

/// Raises the calling thread like [`raise_current_thread`], then says in the log what
/// macOS granted. Warns, once per process, when that is less than the class is worth:
/// the sign that macOS is holding the whole process back.
pub fn raise_current_thread_and_report(priority: ThreadPriority) {
    raise_current_thread(priority);
    let thread = std::thread::current();
    let name = thread.name().unwrap_or("unnamed");
    let Some(granted) = current_thread_priority() else {
        return;
    };
    if granted >= priority.granted_at_least() {
        log::info!("Thread {name} runs at priority {granted} ({priority:?})");
        return;
    }
    static REPORTED: AtomicBool = AtomicBool::new(false);
    if REPORTED.swap(true, Ordering::Relaxed) {
        return;
    }
    log::warn!(
        "Thread {name} asked for {priority:?} priority and runs at {granted}, where at least {} was expected. macOS is holding Chord back, so it will respond late when the machine is busy. Ordinary work runs at 31; 20 means Chord was started as a background job, and 4 that it is in App Nap",
        priority.granted_at_least()
    );
}

/// The priority macOS is running the calling thread at now, or `None` where that
/// cannot be read. Higher runs sooner; ordinary work is 31.
pub fn current_thread_priority() -> Option<i32> {
    #[cfg(target_os = "macos")]
    return macos::current_thread_priority();
    #[cfg(not(target_os = "macos"))]
    None
}

/// Keeps macOS from throttling Chord while none of its windows is on screen, which is
/// most of the time. Lasts for the life of the process. Call from the app process only.
pub fn stay_responsive_in_background() {
    #[cfg(target_os = "macos")]
    macos::stay_responsive_in_background();
}

/// Gives the calling process the role macOS gives an accessory application, so a
/// process Chord started is no longer capped at 31. For a package worker, which gets
/// that role from no `NSApplication` of its own. A failure goes to stderr, which a
/// worker forwards to Chord's log.
///
/// Measured on children of an app opened through LaunchServices, each asking for
/// user-initiated: a plain child ran at 31; one with an accessory `NSApplication` and
/// one that took this role both had role 7 and ran at 46, and still did 70 s later.
pub fn take_application_role() {
    #[cfg(target_os = "macos")]
    macos::take_application_role();
}

/// Gives a process this one started the role [`take_application_role`] takes, so what
/// a chord runs is scheduled like an application rather than like a batch job. Call
/// right after starting it. A process that has already exited is left alone; any other
/// failure is reported once and leaves the child at ordinary priority.
///
/// Measured on children of an app opened through LaunchServices: a child's main
/// thread ran at 31 as started and at 46 once its parent gave it the role. Its own
/// children ran at 31 again.
pub fn give_application_role(pid: u32) {
    #[cfg(target_os = "macos")]
    macos::give_application_role(pid);
    #[cfg(not(target_os = "macos"))]
    let _ = pid;
}

/// Gives every process the calling process starts from now on the application role
/// (see [`give_application_role`]), for the life of the process. For a package
/// worker: everything a package starts is part of a chord someone is waiting on, and
/// Bun starts it where Chord cannot reach. macOS says when the process has forked, so
/// the thread this starts sleeps until then.
pub fn give_children_application_role() {
    #[cfg(target_os = "macos")]
    macos::give_children_application_role();
}

#[cfg(target_os = "macos")]
mod macos {
    use super::ThreadPriority;
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    use std::sync::atomic::{AtomicBool, Ordering};

    pub(super) fn raise_current_thread(priority: ThreadPriority) {
        let class = match priority {
            // Also what a real-time thread falls back to, should macOS refuse it.
            ThreadPriority::RealTime | ThreadPriority::Interactive => {
                libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE
            }
            ThreadPriority::Initiated => libc::qos_class_t::QOS_CLASS_USER_INITIATED,
        };
        // SAFETY: changes only the calling thread's scheduling class.
        let status = unsafe { libc::pthread_set_qos_class_self_np(class, 0) };
        if status != 0 {
            log::warn!(
                "Could not raise the priority of thread {:?} to {priority:?} (error {status})",
                std::thread::current().name()
            );
        }
        if priority == ThreadPriority::RealTime {
            make_current_thread_real_time();
        }
    }

    /// Asks for up to half a millisecond of processor time within two milliseconds of
    /// each wake-up. macOS takes the thread back out of real time if it keeps running
    /// past what it asked for, so a bug here cannot take over a core.
    #[allow(deprecated)]
    fn make_current_thread_real_time() {
        let mut timebase = libc::mach_timebase_info { numer: 1, denom: 1 };
        // SAFETY: the output points to live storage.
        unsafe { libc::mach_timebase_info(&mut timebase) };
        let ticks = |nanoseconds: u64| {
            let ticks =
                nanoseconds * u64::from(timebase.denom.max(1)) / u64::from(timebase.numer.max(1));
            u32::try_from(ticks).unwrap_or(u32::MAX)
        };
        let mut policy = libc::thread_time_constraint_policy {
            period: 0,
            computation: ticks(500_000),
            constraint: ticks(2_000_000),
            preemptible: 1,
        };
        // SAFETY: the policy outlives the call, its size matches the count, and the
        // port names the calling thread without taking a reference to release.
        let status = unsafe {
            libc::thread_policy_set(
                libc::pthread_mach_thread_np(libc::pthread_self()),
                libc::THREAD_TIME_CONSTRAINT_POLICY as _,
                (&raw mut policy).cast(),
                libc::THREAD_TIME_CONSTRAINT_POLICY_COUNT,
            )
        };
        if status != 0 {
            log::warn!(
                "Could not make thread {:?} real-time (error {status}); it stays user-interactive",
                std::thread::current().name()
            );
        }
    }

    pub(super) fn current_thread_priority() -> Option<i32> {
        let mut info = std::mem::MaybeUninit::<libc::thread_extended_info>::zeroed();
        let mut count = libc::THREAD_EXTENDED_INFO_COUNT;
        // SAFETY: the buffer is as large as the count says, and the port names the
        // calling thread without taking a reference to release.
        let status = unsafe {
            libc::thread_info(
                libc::pthread_mach_thread_np(libc::pthread_self()),
                libc::THREAD_EXTENDED_INFO as _,
                info.as_mut_ptr().cast(),
                &mut count,
            )
        };
        if status != 0 {
            return None;
        }
        // SAFETY: the kernel filled the structure when it reported success.
        Some(unsafe { info.assume_init() }.pth_priority)
    }

    pub(super) fn stay_responsive_in_background() {
        // Both are needed. Measured on an app with a Dock icon and no window on screen:
        // with neither, or with only the second, every thread dropped to priority 4
        // within 45 seconds; with only the first, to 20; with both, none dropped.
        // Neither keeps the Mac awake.
        let options = NSActivityOptions::UserInitiatedAllowingIdleSystemSleep
            | NSActivityOptions::LatencyCritical;
        let reason = NSString::from_str("Every keystroke waits for Chord to answer");
        let activity =
            NSProcessInfo::processInfo().beginActivityWithOptions_reason(options, &reason);
        // The activity ends when its token is released, so it never is.
        std::mem::forget(activity);
    }

    /// From <mach/task_policy.h>, which libc does not bind.
    const TASK_CATEGORY_POLICY: u32 = 1;
    const TASK_DEFAULT_APPLICATION: i32 = 7;

    unsafe extern "C" {
        fn task_policy_set(
            task: libc::mach_port_t,
            flavor: u32,
            policy: *mut i32,
            count: u32,
        ) -> libc::kern_return_t;
    }

    pub(super) fn take_application_role() {
        let mut role = TASK_DEFAULT_APPLICATION;
        // libc's deprecated accessor still exposes the platform's mach_task_self macro.
        #[allow(deprecated)]
        // SAFETY: reads the calling task's own port name; nothing to release.
        let task = unsafe { libc::mach_task_self() };
        // SAFETY: the policy is the one integer the count says, and outlives the call.
        let status = unsafe { task_policy_set(task, TASK_CATEGORY_POLICY, &raw mut role, 1) };
        if status != 0 {
            eprintln!(
                "Could not give this process an application's role (error {status}); macOS keeps it at priority 31 or below"
            );
        }
    }

    /// From <sys/resource.h>, in the part the SDK leaves out: the role of another
    /// process of the same user, which `task_policy_set` cannot reach. This one is
    /// `TASK_DEFAULT_APPLICATION` again.
    const PRIO_DARWIN_ROLE: libc::c_int = 6;
    const PRIO_DARWIN_ROLE_UI: libc::c_int = 2;

    pub(super) fn give_application_role(pid: u32) {
        // SAFETY: a system call on plain integers.
        let status = unsafe { libc::setpriority(PRIO_DARWIN_ROLE, pid, PRIO_DARWIN_ROLE_UI) };
        if status == 0 {
            return;
        }
        let error = std::io::Error::last_os_error();
        // A short command can be gone before its parent gets here. And macOS refuses
        // (`ENOTSUP`) for a process that is not part of an application, as when a
        // development build or a test is started from a terminal: nothing is capped
        // there to begin with.
        if matches!(error.raw_os_error(), Some(libc::ESRCH | libc::ENOTSUP)) {
            return;
        }
        static REPORTED: AtomicBool = AtomicBool::new(false);
        if !REPORTED.swap(true, Ordering::Relaxed) {
            // Also reaches the log from a package worker, which has no logger.
            eprintln!(
                "Could not give process {pid} an application's role: {error}. What chords start runs at ordinary priority, slowly when the machine is busy"
            );
        }
    }

    pub(super) fn give_children_application_role() {
        let started = std::thread::Builder::new()
            .name("chord-child-priority".into())
            .spawn(|| {
                // A child runs at ordinary priority until this thread has seen it.
                raise_current_thread(ThreadPriority::Interactive);
                if let Err(error) = watch_children(give_application_role) {
                    eprintln!(
                        "Stopped raising the priority of the processes this one starts: {error}"
                    );
                }
            });
        if let Err(error) = started {
            eprintln!("Could not start the thread that raises child processes: {error}");
        }
    }

    /// Calls `on_child` once for each process this one starts from now on, as macOS
    /// reports that this process forked. Returns only on failure.
    pub(super) fn watch_children(mut on_child: impl FnMut(u32)) -> std::io::Result<()> {
        let own_pid = std::process::id();
        // SAFETY: creates a descriptor this function owns for the life of the process.
        let queue = unsafe { libc::kqueue() };
        if queue < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let change = libc::kevent {
            ident: own_pid as usize,
            filter: libc::EVFILT_PROC,
            // One event however many children started since the last look.
            flags: libc::EV_ADD | libc::EV_CLEAR,
            fflags: libc::NOTE_FORK,
            data: 0,
            udata: std::ptr::null_mut(),
        };
        // SAFETY: one valid change, no event buffer.
        let registered =
            unsafe { libc::kevent(queue, &change, 1, std::ptr::null_mut(), 0, std::ptr::null()) };
        if registered < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // The children it already has are not new.
        let mut raised: std::collections::HashSet<u32> = child_pids(own_pid).into_iter().collect();
        loop {
            // SAFETY: plain data, filled in by the call below.
            let mut event: libc::kevent = unsafe { std::mem::zeroed() };
            // SAFETY: room for the one event asked for, no timeout.
            let count = unsafe {
                libc::kevent(queue, std::ptr::null(), 0, &mut event, 1, std::ptr::null())
            };
            if count < 0 {
                let error = std::io::Error::last_os_error();
                if error.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(error);
            }
            let children = child_pids(own_pid);
            for &child in &children {
                if raised.insert(child) {
                    on_child(child);
                }
            }
            // Forget the ones that are gone, so a reused process ID is raised again.
            raised.retain(|child| children.contains(child));
        }
    }

    /// The processes whose parent is `pid`.
    fn child_pids(pid: u32) -> Vec<u32> {
        let mut pids = vec![0 as libc::pid_t; 64];
        loop {
            let bytes = (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int;
            // SAFETY: the buffer is as large as the call is told.
            let count = unsafe {
                libc::proc_listchildpids(pid as libc::pid_t, pids.as_mut_ptr().cast(), bytes)
            };
            let Ok(count) = usize::try_from(count) else {
                return Vec::new();
            };
            // A full buffer may have left some out.
            if count < pids.len() {
                pids.truncate(count);
                return pids
                    .into_iter()
                    .filter_map(|pid| u32::try_from(pid).ok())
                    .collect();
            }
            pids.resize(pids.len() * 4, 0);
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    fn requested_class() -> u32 {
        let mut class = libc::qos_class_t::QOS_CLASS_UNSPECIFIED;
        let mut relative = 0;
        // SAFETY: both outputs point to live storage.
        let status = unsafe {
            libc::pthread_get_qos_class_np(libc::pthread_self(), &mut class, &mut relative)
        };
        assert_eq!(status, 0);
        class as u32
    }

    fn on_a_new_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        std::thread::spawn(work).join().unwrap()
    }

    #[test]
    fn raises_the_calling_thread_only() {
        let interactive = on_a_new_thread(|| {
            raise_current_thread(ThreadPriority::Interactive);
            requested_class()
        });
        assert_eq!(
            interactive,
            libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE as u32
        );
        let initiated = on_a_new_thread(|| {
            raise_current_thread(ThreadPriority::Initiated);
            requested_class()
        });
        assert_eq!(
            initiated,
            libc::qos_class_t::QOS_CLASS_USER_INITIATED as u32
        );
        let untouched = on_a_new_thread(requested_class);
        assert_ne!(
            untouched,
            libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE as u32
        );
    }

    #[test]
    fn a_raised_thread_runs_ahead_of_an_ordinary_one() {
        let ordinary = on_a_new_thread(current_thread_priority).unwrap();
        let initiated = on_a_new_thread(|| {
            raise_current_thread(ThreadPriority::Initiated);
            current_thread_priority()
        })
        .unwrap();
        assert!(
            initiated > ordinary,
            "user-initiated {initiated} is not above ordinary {ordinary}"
        );
    }

    #[test]
    fn a_real_time_thread_runs_ahead_of_every_other_class() {
        let (real_time, interactive) = (
            on_a_new_thread(|| {
                raise_current_thread(ThreadPriority::RealTime);
                current_thread_priority()
            })
            .unwrap(),
            on_a_new_thread(|| {
                raise_current_thread(ThreadPriority::Interactive);
                current_thread_priority()
            })
            .unwrap(),
        );
        assert!(
            real_time >= ThreadPriority::RealTime.granted_at_least(),
            "a real-time thread runs at {real_time}"
        );
        assert!(real_time > interactive);
    }

    #[test]
    fn staying_responsive_in_background_can_be_asked_for_off_the_main_thread() {
        stay_responsive_in_background();
    }

    #[test]
    fn a_process_hears_of_each_child_it_starts() {
        let (seen, children) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            macos::watch_children(move |pid| {
                let _ = seen.send(pid);
            })
        });
        // Other tests start processes too, so wait for these two in particular.
        for _ in 0..2 {
            // Registering takes the watcher a moment; a child started before it is not new.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            let mut heard = false;
            while !heard && std::time::Instant::now() < deadline {
                let mut child = std::process::Command::new("/bin/sleep")
                    .arg("0.2")
                    .spawn()
                    .unwrap();
                let pid = child.id();
                let wait = std::time::Instant::now() + std::time::Duration::from_millis(500);
                while let Ok(seen) =
                    children.recv_timeout(wait.saturating_duration_since(std::time::Instant::now()))
                {
                    if seen == pid {
                        heard = true;
                        break;
                    }
                }
                child.wait().unwrap();
            }
            assert!(
                heard,
                "the watcher never reported a child this test started"
            );
        }
    }

    #[test]
    fn giving_the_role_to_a_process_that_is_gone_or_outside_an_application_is_quiet() {
        let mut child = std::process::Command::new("/usr/bin/true").spawn().unwrap();
        let pid = child.id();
        // A test runs outside an application, where macOS refuses; neither that nor
        // an exited process is an error to report.
        give_application_role(pid);
        child.wait().unwrap();
        give_application_role(pid);
    }
}
