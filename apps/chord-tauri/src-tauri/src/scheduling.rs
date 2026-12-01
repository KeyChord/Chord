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

#[cfg(target_os = "macos")]
mod macos {
    use super::ThreadPriority;
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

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
}
