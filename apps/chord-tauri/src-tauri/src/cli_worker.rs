//! Keep the CLI's main thread available to native add-ons while Bun runs on its worker.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub fn run<F, Fut, R>(task: F) -> anyhow::Result<R>
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = anyhow::Result<R>>,
    R: Send + 'static,
{
    run_with_ui(task, false)
}

pub fn run_package<F, Fut>(task: F) -> anyhow::Result<()>
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = anyhow::Result<()>>,
{
    run_with_ui(task, true)
}

fn run_with_ui<F, Fut, R>(task: F, package_ui: bool) -> anyhow::Result<R>
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = anyhow::Result<R>>,
    R: Send + 'static,
{
    let state = Arc::new(LoopState::default());

    // Install a source before starting the worker: an empty macOS run loop returns
    // immediately instead of waiting for main-queue work.
    #[cfg(target_os = "macos")]
    let main_loop = MainLoop::new(package_ui, state.clone());
    #[cfg(target_os = "macos")]
    if package_ui {
        chords_lib::raise_package_worker_main_thread();
    }

    let worker = std::thread::spawn({
        let state = state.clone();
        move || {
            // Also on a panic: the main thread must never be left waiting.
            let _finished = Finished { state, package_ui };
            let mut builder = if package_ui {
                tokio::runtime::Builder::new_current_thread()
            } else {
                tokio::runtime::Builder::new_multi_thread()
            };
            let runtime = builder.enable_all().build()?;
            runtime.block_on(task())
        }
    });

    #[cfg(target_os = "macos")]
    while !state.finished.load(Ordering::SeqCst) {
        main_loop.tick();
    }

    // Joining only after completion on macOS avoids starving Swift's MainActor.
    // Other platforms retain their existing blocking wait.
    let result = worker.join();
    chords_lib::native_input::release_standalone_mouse();
    result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// What the main thread and the worker thread tell each other.
#[derive(Default)]
struct LoopState {
    /// The worker thread is done.
    finished: AtomicBool,
    /// A package worker's main thread waits for AppKit events, so only a posted event
    /// wakes it. Before, it waits in its run loop, which waking is enough for.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pumping_events: AtomicBool,
}

/// Marks the worker thread as done when it ends, however it ends.
struct Finished {
    state: Arc<LoopState>,
    package_ui: bool,
}

impl Drop for Finished {
    fn drop(&mut self) {
        self.state.finished.store(true, Ordering::SeqCst);
        #[cfg(target_os = "macos")]
        if self.package_ui {
            wake_main_thread(&self.state);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = self.package_ui;
    }
}

/// Makes the package worker's main thread, which waits with no time limit, return and
/// notice that the worker thread is done.
#[cfg(target_os = "macos")]
fn wake_main_thread(state: &LoopState) {
    // Waiting in its run loop, the main thread looks at `finished` before every wait
    // (see `before_waiting`), so a wake-up is all it needs, even one that comes early.
    if let Some(main) = objc2_core_foundation::CFRunLoop::main() {
        main.wake_up();
    }
    // The main thread sets `pumping_events` and then reads `finished`, the reverse of
    // this thread, so at least one of the two sees what the other stored.
    if state.pumping_events.load(Ordering::SeqCst) {
        post_wake_event();
    }
}

/// Wakes a main thread waiting for AppKit's next event.
#[cfg(target_os = "macos")]
fn post_wake_event() {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
    use objc2_foundation::NSPoint;

    // SAFETY: an event may be created on any thread.
    let event = unsafe {
        NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            NSEventType::ApplicationDefined,
            NSPoint::new(0.0, 0.0),
            NSEventModifierFlags::empty(),
            0.0,
            0,
            None,
            0,
            0,
            0,
        )
    };
    let Some(event) = event else {
        return;
    };
    // SAFETY: the application object exists (the main thread pumps its events), and
    // AppKit documents `postEvent:atStart:` as callable from other threads.
    unsafe {
        let application: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![application, postEvent: &*event, atStart: false];
    }
}

/// Has the process check in with LaunchServices as a UI element, as if Chord.app's
/// Info.plist said `LSUIElement`. Must run before anything creates `NSApplication`.
///
/// A package worker runs Chord.app's own executable, and `NSApplication` registers the
/// process under that bundle's Info.plist, which makes it an ordinary app. The Dock
/// then added a bouncing Chord tile for every worker that started and kept it until
/// `setActivationPolicy(Accessory)` took effect, seconds later on a busy Mac. The
/// check-in reads the main bundle's Info dictionary, which Foundation keeps mutable,
/// so a key set there first means the Dock never adds the tile.
#[cfg(target_os = "macos")]
fn check_in_as_ui_element() {
    use objc2::msg_send;
    use objc2_foundation::{NSBundle, NSNumber, NSString};

    let Some(info) = NSBundle::mainBundle().infoDictionary() else {
        return;
    };
    let key = NSString::from_str("LSUIElement");
    let value = NSNumber::numberWithBool(true);
    // Were the dictionary ever immutable, this raises and the worker shows in the Dock
    // if its package makes an `NSApplication`.
    let result = objc2::exception::catch(std::panic::AssertUnwindSafe(|| {
        // SAFETY: `setObject:forKey:` takes an object and a copyable key, which these are.
        let _: () = unsafe { msg_send![&*info, setObject: &*value, forKey: &*key] };
    }));
    if let Err(exception) = result {
        eprintln!("Could not keep this package worker out of the Dock: {exception:?}");
    }
}

#[cfg(target_os = "macos")]
struct MainLoop {
    run_loop: objc2::rc::Retained<objc2_foundation::NSRunLoop>,
    port: objc2::rc::Retained<objc2_foundation::NSMachPort>,
    package: Option<PackageLoop>,
}

#[cfg(target_os = "macos")]
impl MainLoop {
    fn new(package_ui: bool, state: Arc<LoopState>) -> Self {
        use objc2_foundation::{NSDefaultRunLoopMode, NSMachPort, NSRunLoop};

        assert!(
            objc2::MainThreadMarker::new().is_some(),
            "CLI must start on the main thread"
        );
        let run_loop = NSRunLoop::mainRunLoop();
        let port = NSMachPort::new();
        // SAFETY: The port and run loop are owned and accessed on the main thread.
        unsafe { run_loop.addPort_forMode(&port, NSDefaultRunLoopMode) };
        let package = package_ui.then(|| {
            // Before the package can make an `NSApplication`.
            check_in_as_ui_element();
            PackageLoop::new(state)
        });
        Self {
            run_loop,
            port,
            package,
        }
    }

    fn tick(&self) {
        objc2::rc::autoreleasepool(|_| {
            if let Some(package) = &self.package {
                package.tick();
            } else {
                // A CLI run is short and bounds the wait.
                let deadline = objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(0.01);
                self.run_loop.runUntilDate(&deadline);
            }
        });
    }
}

#[cfg(target_os = "macos")]
impl Drop for MainLoop {
    fn drop(&mut self) {
        // SAFETY: Remove the same source on the thread where it was installed.
        unsafe {
            self.run_loop
                .removePort_forMode(&self.port, objc2_foundation::NSDefaultRunLoopMode);
        }
        self.port.invalidate();
    }
}

/// A package worker's main thread. It lives as long as the app and sits idle most of
/// that time, so it waits with no time limit.
///
/// It makes no `NSApplication`: that took about 120 ms and 6 MB of the 13 MB worker,
/// and no package needed one. The run loop alone serves Swift's MainActor, main-queue
/// work, timers and run-loop sources. Should the package make an `NSApplication`, to
/// show a window, the loop switches to waiting for AppKit events, which its windows
/// need, as every worker did before.
#[cfg(target_os = "macos")]
struct PackageLoop {
    state: Arc<LoopState>,
    observer: objc2_core_foundation::CFRetained<objc2_core_foundation::CFRunLoopObserver>,
    application: std::cell::OnceCell<objc2::rc::Retained<objc2_app_kit::NSApplication>>,
}

#[cfg(target_os = "macos")]
impl PackageLoop {
    fn new(state: Arc<LoopState>) -> Self {
        use objc2_core_foundation::{
            CFRunLoop, CFRunLoopActivity, CFRunLoopObserver, CFRunLoopObserverContext,
            kCFRunLoopDefaultMode,
        };

        let mut context = CFRunLoopObserverContext {
            version: 0,
            info: Arc::as_ptr(&state).cast_mut().cast(),
            retain: None,
            release: None,
            copyDescription: None,
        };
        // SAFETY: the callout matches the observer signature, and `info` points to the
        // `LoopState` this struct keeps alive until it invalidates the observer.
        let observer = unsafe {
            CFRunLoopObserver::new(
                None,
                CFRunLoopActivity::BeforeWaiting.0,
                true,
                0,
                Some(before_waiting),
                &mut context,
            )
        }
        .expect("failed to create the package worker's run-loop observer");
        CFRunLoop::main()
            .expect("the main thread has a run loop")
            // SAFETY: Core Foundation owns this immutable process-lifetime mode.
            .add_observer(Some(&observer), unsafe { kCFRunLoopDefaultMode });
        Self {
            state,
            observer,
            application: std::cell::OnceCell::new(),
        }
    }

    fn tick(&self) {
        if let Some(application) = self.application.get() {
            let event = application.nextEventMatchingMask_untilDate_inMode_dequeue(
                objc2_app_kit::NSEventMask::Any,
                Some(&objc2_foundation::NSDate::distantFuture()),
                // SAFETY: Foundation owns this immutable process-lifetime run-loop mode.
                unsafe { objc2_foundation::NSDefaultRunLoopMode },
                true,
            );
            if let Some(event) = event {
                application.sendEvent(&event);
            }
            application.updateWindows();
            return;
        }
        // Returns once `before_waiting` stops it: the worker thread is done, or the
        // package made an `NSApplication`.
        objc2_core_foundation::CFRunLoop::run_in_mode(
            // SAFETY: Core Foundation owns this immutable process-lifetime mode.
            unsafe { objc2_core_foundation::kCFRunLoopDefaultMode },
            1.0e10,
            false,
        );
        if chords_lib::native_input::has_application() {
            self.pump_events();
        }
    }

    /// Switches to waiting for AppKit events, for the `NSApplication` the package made.
    fn pump_events(&self) {
        use objc2_app_kit::{NSApplication, NSRunningApplication};

        let main_thread = objc2::MainThreadMarker::new().expect("runs on the main thread");
        // Returns the package's application; it exists already.
        let application = NSApplication::sharedApplication(main_thread);
        self.observer.invalidate();
        self.state.pumping_events.store(true, Ordering::SeqCst);
        // What `-[NSApplication run]` would do first, and what the worker did when it
        // made the application itself.
        if !NSRunningApplication::currentApplication().isFinishedLaunching() {
            application.finishLaunching();
        }
        let _ = self.application.set(application);
        // `run_with_ui` reads `finished` next, after `pumping_events` was set: see
        // `wake_main_thread`.
    }
}

#[cfg(target_os = "macos")]
impl Drop for PackageLoop {
    fn drop(&mut self) {
        // Before `state` goes: the observer's `info` points into it.
        self.observer.invalidate();
    }
}

/// Stops the package worker's run loop before it goes to sleep when the main thread
/// has something else to do: end, or wait for AppKit events instead.
#[cfg(target_os = "macos")]
unsafe extern "C-unwind" fn before_waiting(
    _observer: *mut objc2_core_foundation::CFRunLoopObserver,
    _activity: objc2_core_foundation::CFRunLoopActivity,
    info: *mut std::ffi::c_void,
) {
    // SAFETY: `info` is the `LoopState` that `PackageLoop` keeps alive while the
    // observer is installed.
    let state = unsafe { &*info.cast_const().cast::<LoopState>() };
    if state.finished.load(Ordering::SeqCst) || chords_lib::native_input::has_application() {
        if let Some(run_loop) = objc2_core_foundation::CFRunLoop::current() {
            run_loop.stop();
        }
    }
}
