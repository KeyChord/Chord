//! Main-thread Accessibility and workspace observers, owned entirely by Rust.
use block2::RcBlock;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, ProtocolObject},
};
use objc2_app_kit::{
    NSRunningApplication, NSWorkspace, NSWorkspaceApplicationKey,
    NSWorkspaceDidActivateApplicationNotification, NSWorkspaceDidDeactivateApplicationNotification,
    NSWorkspaceDidLaunchApplicationNotification, NSWorkspaceDidTerminateApplicationNotification,
    NSWorkspaceDidWakeNotification,
};
use objc2_application_services::{AXError, AXObserver, AXUIElement};
use objc2_core_foundation::{
    CFArray, CFRetained, CFRunLoop, CFRunLoopSource, CFString, CFType, ConcreteType,
    kCFRunLoopCommonModes,
};
use objc2_foundation::{
    NSArray, NSDictionary, NSKeyValueChangeKey, NSKeyValueChangeNewKey, NSKeyValueChangeOldKey,
    NSKeyValueObservingOptions, NSNotification, NSNotificationCenter,
    NSObjectNSKeyValueObserverRegistration, NSObjectProtocol, NSOperationQueue, NSString,
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::{HashMap, HashSet},
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::NonNull,
    rc::{Rc, Weak},
    sync::atomic::{AtomicBool, Ordering},
};

const PANEL_SERVICE: &str = "com.apple.appkit.xpc.openAndSavePanelService";

/// Asks every running app for its bundle ID, which costs more with each app.
pub(super) fn scan_panel_services() -> HashSet<i32> {
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| {
            app.bundleIdentifier()
                .is_some_and(|id| id.to_string() == PANEL_SERVICE)
        })
        .map(|app| app.processIdentifier())
        .collect()
}

/// The running Open/Save panel services, kept from changes instead of a scan per event.
struct PanelServices {
    pids: HashSet<i32>,
    /// The next refresh must scan: at start, on wake, and after an unclear change.
    rescan: bool,
}

#[derive(Debug, Default, PartialEq)]
struct ServiceChange {
    changed: bool,
    /// Services that ended. Their PIDs can be reused, so their observers must go.
    ended: Vec<i32>,
}

impl PanelServices {
    fn apply(&mut self, removed: &[i32], added: &[(i32, Option<String>)]) -> ServiceChange {
        let mut change = ServiceChange::default();
        for &pid in removed {
            if self.pids.remove(&pid) {
                change.ended.push(pid);
            } else if pid <= 0 && !self.pids.is_empty() {
                // An app that no longer knows its PID may have been a service.
                self.rescan = true;
                change.changed = true;
            }
        }
        for (pid, bundle_id) in added {
            match bundle_id.as_deref() {
                Some(PANEL_SERVICE) => {
                    change.changed |= self.pids.insert(*pid);
                }
                // The PID went to another app, and the service's end was missed.
                Some(_) => {
                    if self.pids.remove(pid) {
                        change.ended.push(*pid);
                    }
                }
                // Not known yet: ask again at the next refresh, as every refresh used to.
                None => self.rescan = true,
            }
        }
        change.changed |= !change.ended.is_empty();
        change
    }
}

struct RunningAppsIvars {
    listener: Weak<Listener>,
    /// A change could not be applied. Atomic so that a call on another thread can set it.
    missed: AtomicBool,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ChordRunningAppsObserver"]
    #[ivars = RunningAppsIvars]
    struct RunningAppsObserver;

    impl RunningAppsObserver {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe_value(
            &self,
            _key_path: Option<&NSString>,
            _object: Option<&AnyObject>,
            change: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>,
            _context: *mut c_void,
        ) {
            let mut applied = false;
            contain_callback(|| applied = self.apply(change));
            if !applied {
                self.ivars().missed.store(true, Ordering::Release);
            }
        }
    }
);

impl RunningAppsObserver {
    /// AppKit reports launches and exits of the panel service only through
    /// `runningApplications`, not through the workspace's launch notifications.
    fn start(main_thread: MainThreadMarker, listener: &Rc<Listener>) -> Retained<Self> {
        let this = Self::alloc(main_thread).set_ivars(RunningAppsIvars {
            listener: Rc::downgrade(listener),
            missed: AtomicBool::new(false),
        });
        // SAFETY: NSObject's init has this signature.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        // SAFETY: Listener keeps the observer alive and calls stop before releasing it.
        unsafe {
            NSWorkspace::sharedWorkspace().addObserver_forKeyPath_options_context(
                &this,
                &NSString::from_str("runningApplications"),
                NSKeyValueObservingOptions::New | NSKeyValueObservingOptions::Old,
                std::ptr::null_mut(),
            )
        };
        this
    }

    fn stop(&self) {
        // SAFETY: start registered this observer, and Listener stops it once.
        unsafe {
            NSWorkspace::sharedWorkspace()
                .removeObserver_forKeyPath(self, &NSString::from_str("runningApplications"))
        };
    }

    /// Returns false when the change is unreadable and only a scan can help.
    fn apply(&self, change: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>) -> bool {
        // AppKit delivers on the main thread; the Rc must not be touched on another.
        if MainThreadMarker::new().is_none() {
            return false;
        }
        let Some(listener) = self.ivars().listener.upgrade() else {
            return true;
        };
        let removed = changed_apps(change, unsafe { NSKeyValueChangeOldKey });
        let added = changed_apps(change, unsafe { NSKeyValueChangeNewKey });
        let (Some(removed), Some(added)) = (removed, added) else {
            listener.schedule_refresh();
            return false;
        };
        if removed.is_empty() && added.is_empty() {
            listener.schedule_refresh();
            return false;
        }
        let removed: Vec<_> = removed.iter().map(|app| app.processIdentifier()).collect();
        let added: Vec<_> = added
            .iter()
            .map(|app| {
                let id = app.bundleIdentifier().map(|id| id.to_string());
                (app.processIdentifier(), id)
            })
            .collect();
        listener.services_changed(&removed, &added);
        true
    }
}

/// The apps under one key of a change: empty without the key, None if it holds anything else.
fn changed_apps(
    change: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>,
    key: &NSKeyValueChangeKey,
) -> Option<Vec<Retained<NSRunningApplication>>> {
    let Some(value) = change?.objectForKey(key) else {
        return Some(Vec::new());
    };
    let apps = value.downcast::<NSArray>().ok()?;
    apps.iter()
        .map(|app| app.downcast::<NSRunningApplication>().ok())
        .collect()
}

pub(crate) fn attribute<T: ConcreteType>(
    element: &AXUIElement,
    name: &'static str,
) -> Option<CFRetained<T>> {
    read_attribute(element, name).ok()
}

pub(crate) fn read_attribute<T: ConcreteType>(
    element: &AXUIElement,
    name: &'static str,
) -> Result<CFRetained<T>, AXError> {
    let mut raw: *const CFType = std::ptr::null();
    // SAFETY: the out parameter is live storage; copy transfers an owned CF value.
    let error = unsafe {
        element.copy_attribute_value(&CFString::from_static_str(name), NonNull::from(&mut raw))
    };
    let value =
        NonNull::new(raw.cast_mut()).map(|pointer| unsafe { CFRetained::from_raw(pointer) });
    if error != AXError::Success {
        return Err(error);
    }
    value
        .and_then(|value| value.downcast::<T>().ok())
        .ok_or(AXError::NoValue)
}

fn is_picker(element: &AXUIElement) -> bool {
    attribute::<CFString>(element, "AXIdentifier").is_some_and(|identifier| {
        matches!(identifier.to_string().as_str(), "open-panel" | "save-panel")
    })
}

fn inside_picker(element: &AXUIElement) -> bool {
    let mut current = Some(unsafe { CFRetained::retain(NonNull::from(element)) });
    for _ in 0..32 {
        let Some(element) = current.take() else {
            break;
        };
        if is_picker(&element) {
            return true;
        }
        current = attribute(&element, "AXParent");
    }
    false
}

fn has_picker_sheet(window: &AXUIElement) -> bool {
    is_picker(window)
        || attribute::<CFArray>(window, "AXChildren").is_some_and(|children| {
            // AXChildren contains CF objects; individual element types are checked below.
            let children = unsafe { children.cast_unchecked::<CFType>() };
            children
                .iter()
                .any(|child| child.downcast_ref::<AXUIElement>().is_some_and(is_picker))
        })
}

struct ProcessObserver {
    _observer: CFRetained<AXObserver>,
    _application: CFRetained<AXUIElement>,
    source: CFRetained<CFRunLoopSource>,
    run_loop: CFRetained<CFRunLoop>,
}

impl ProcessObserver {
    fn new(pid: i32, listener: &Rc<Listener>) -> Option<Self> {
        let application = unsafe { AXUIElement::new_application(pid) };
        unsafe { application.set_messaging_timeout(0.15) };
        let mut pointer = std::ptr::null_mut();
        let error = unsafe {
            AXObserver::create(
                pid,
                Some(accessibility_changed),
                NonNull::from(&mut pointer),
            )
        };
        let observer = NonNull::new(pointer).map(|p| unsafe { CFRetained::from_raw(p) })?;
        if error != AXError::Success {
            return None;
        }
        let mut subscribed = false;
        for name in [
            "AXWindowCreated",
            "AXSheetCreated",
            "AXFocusedWindowChanged",
            "AXFocusedUIElementChanged",
            "AXUIElementDestroyed",
        ] {
            // SAFETY: Listener owns this observer, removes its source before being
            // dropped, and both registration and callbacks are on the main thread.
            let result = unsafe {
                observer.add_notification(
                    &application,
                    &CFString::from_static_str(name),
                    Rc::as_ptr(listener).cast_mut().cast(),
                )
            };
            if result == AXError::Success {
                subscribed = true;
            } else if result != AXError::NotificationUnsupported {
                log::debug!("File picker subscription {name} for pid {pid} failed: {result:?}");
            }
        }
        if !subscribed {
            return None;
        }
        let source = unsafe { observer.run_loop_source() };
        let run_loop = CFRunLoop::main()?;
        run_loop.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
        Some(Self {
            _observer: observer,
            _application: application,
            source,
            run_loop,
        })
    }
}

impl Drop for ProcessObserver {
    fn drop(&mut self) {
        self.run_loop
            .remove_source(Some(&self.source), unsafe { kCFRunLoopCommonModes });
    }
}

/// Rc and MainThreadMarker keep AppKit/AX resources on their owning thread.
/// Dropping the listener unregisters everything and clears cached context.
pub(super) struct Listener {
    _main_thread: MainThreadMarker,
    processes: RefCell<HashMap<i32, ProcessObserver>>,
    center: Retained<NSNotificationCenter>,
    tokens: RefCell<Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,
    services: RefCell<PanelServices>,
    running_apps: OnceCell<Retained<RunningAppsObserver>>,
    pending: Cell<bool>,
    changed: Box<dyn Fn(bool)>,
}

impl Listener {
    pub(super) fn start(
        main_thread: MainThreadMarker,
        changed: impl Fn(bool) + 'static,
    ) -> Rc<Self> {
        let listener = Rc::new(Self {
            _main_thread: main_thread,
            processes: RefCell::new(HashMap::new()),
            center: NSWorkspace::sharedWorkspace().notificationCenter(),
            tokens: RefCell::new(Vec::new()),
            services: RefCell::new(PanelServices {
                pids: HashSet::new(),
                rescan: true,
            }),
            running_apps: OnceCell::new(),
            pending: Cell::new(false),
            changed: Box::new(changed),
        });
        let queue = NSOperationQueue::mainQueue();
        for name in unsafe {
            [
                NSWorkspaceDidActivateApplicationNotification,
                NSWorkspaceDidDeactivateApplicationNotification,
                NSWorkspaceDidLaunchApplicationNotification,
                NSWorkspaceDidTerminateApplicationNotification,
                NSWorkspaceDidWakeNotification,
            ]
        } {
            let weak = Rc::downgrade(&listener);
            let block = RcBlock::new(move |notification: NonNull<NSNotification>| {
                contain_callback(|| {
                    let Some(listener) = weak.upgrade() else {
                        return;
                    };
                    let notification = unsafe { notification.as_ref() };
                    if &*notification.name()
                        == unsafe { NSWorkspaceDidTerminateApplicationNotification }
                    {
                        if let Some(app) = notification
                            .userInfo()
                            .and_then(|info| {
                                info.objectForKey(unsafe { NSWorkspaceApplicationKey })
                            })
                            .and_then(|object| object.downcast::<NSRunningApplication>().ok())
                        {
                            listener
                                .processes
                                .borrow_mut()
                                .remove(&app.processIdentifier());
                        }
                    }
                    if &*notification.name() == unsafe { NSWorkspaceDidWakeNotification } {
                        listener.services.borrow_mut().rescan = true;
                    }
                    listener.schedule_refresh();
                });
            });
            // SAFETY: delivery is explicitly on the main queue, so the captured
            // Weak<Rc> never crosses threads; the center copies the block.
            let token = unsafe {
                listener.center.addObserverForName_object_queue_usingBlock(
                    Some(name),
                    None::<&AnyObject>,
                    Some(&queue),
                    &block,
                )
            };
            listener.tokens.borrow_mut().push(token);
        }
        // Observe before the first refresh scans, so that no change falls in between.
        let _ = listener
            .running_apps
            .set(RunningAppsObserver::start(main_thread, &listener));
        contain_callback(|| listener.refresh());
        listener
    }

    fn schedule_refresh(self: &Rc<Self>) {
        if self.pending.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        let block = RcBlock::new(move || {
            contain_callback(|| {
                if let Some(listener) = weak.upgrade() {
                    listener.pending.set(false);
                    listener.refresh();
                }
            })
        });
        if let Some(run_loop) = CFRunLoop::main() {
            // SAFETY: both submission and execution occur on the main run loop.
            // CF copies the escaping block. No timer or repeated polling is used.
            unsafe {
                run_loop.perform_block(
                    kCFRunLoopCommonModes.map(|mode| mode.as_ref()),
                    Some(&block),
                )
            };
            run_loop.wake_up();
        }
    }

    fn services_changed(self: &Rc<Self>, removed: &[i32], added: &[(i32, Option<String>)]) {
        let change = self.services.borrow_mut().apply(removed, added);
        for pid in &change.ended {
            self.processes.borrow_mut().remove(pid);
        }
        if change.changed {
            self.schedule_refresh();
        }
    }

    /// The panel services' PIDs, from a scan only if the kept set may be wrong.
    pub(super) fn panel_services(&self) -> HashSet<i32> {
        let missed = self
            .running_apps
            .get()
            .is_some_and(|observer| observer.ivars().missed.swap(false, Ordering::AcqRel));
        if missed {
            self.services.borrow_mut().rescan = true;
        }
        if self.services.borrow().rescan {
            let pids = scan_panel_services();
            *self.services.borrow_mut() = PanelServices {
                pids,
                rescan: false,
            };
        }
        self.services.borrow().pids.clone()
    }

    fn refresh(self: &Rc<Self>) {
        let workspace = NSWorkspace::sharedWorkspace();
        let frontmost = workspace.frontmostApplication();
        let mut keep = self.panel_services();
        #[cfg(debug_assertions)]
        {
            let scan = scan_panel_services();
            if keep != scan {
                log::warn!("Open/Save panel services: kept {keep:?}, but a scan found {scan:?}");
            }
        }
        if let Some(app) = &frontmost {
            keep.insert(app.processIdentifier());
        }
        let system = unsafe { AXUIElement::new_system_wide() };
        unsafe { system.set_messaging_timeout(0.15) };
        let focused = attribute::<AXUIElement>(&system, "AXFocusedUIElement");
        if let Some(element) = &focused {
            let mut pid = 0;
            if unsafe { element.pid(NonNull::from(&mut pid)) } == AXError::Success && pid > 0 {
                keep.insert(pid);
            }
        }
        {
            let mut processes = self.processes.borrow_mut();
            processes.retain(|pid, _| keep.contains(pid));
            for pid in keep {
                if let std::collections::hash_map::Entry::Vacant(entry) = processes.entry(pid) {
                    if let Some(observer) = ProcessObserver::new(pid, self) {
                        entry.insert(observer);
                    }
                }
            }
        }
        let mut active = focused.as_deref().is_some_and(inside_picker);
        if !active {
            if let Some(frontmost) = frontmost {
                let app = unsafe { AXUIElement::new_application(frontmost.processIdentifier()) };
                unsafe { app.set_messaging_timeout(0.15) };
                active = attribute::<AXUIElement>(&app, "AXFocusedWindow")
                    .as_deref()
                    .is_some_and(has_picker_sheet);
            }
        }
        (self.changed)(active);
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if let Some(observer) = self.running_apps.take() {
            observer.stop();
        }
        for token in self.tokens.get_mut().drain(..) {
            unsafe {
                self.center
                    .removeObserver(AsRef::<AnyObject>::as_ref(&*token))
            };
        }
        self.processes.get_mut().clear();
        contain_callback(|| (self.changed)(false));
    }
}

fn contain_callback(callback: impl FnOnce()) {
    if catch_unwind(AssertUnwindSafe(callback)).is_err() {
        // A custom logging subscriber can panic too; contain that second failure.
        let _ = catch_unwind(|| {
            log::error!("File picker callback panicked; contained at the native boundary");
        });
    }
}

unsafe extern "C-unwind" fn accessibility_changed(
    _observer: NonNull<AXObserver>,
    _element: NonNull<AXUIElement>,
    _notification: NonNull<CFString>,
    context: *mut c_void,
) {
    // Destruction notifications carry an invalid element: never query it.
    contain_callback(|| {
        let pointer = context.cast::<Listener>();
        if pointer.is_null() {
            return;
        }
        // SAFETY: observers are owned by this Listener and callbacks execute on
        // its thread. Hold a strong reference until this callback finishes.
        let listener = unsafe {
            Rc::increment_strong_count(pointer);
            Rc::from_raw(pointer)
        };
        listener.schedule_refresh();
    });
}

#[cfg(test)]
mod tests {
    use super::{PANEL_SERVICE, PanelServices, ServiceChange};
    use std::collections::{BTreeMap, HashSet};

    fn services(pids: &[i32]) -> PanelServices {
        PanelServices {
            pids: pids.iter().copied().collect(),
            rescan: false,
        }
    }

    fn app(pid: i32, bundle_id: &str) -> (i32, Option<String>) {
        (pid, Some(bundle_id.to_owned()))
    }

    fn change(changed: bool, ended: &[i32]) -> ServiceChange {
        ServiceChange {
            changed,
            ended: ended.to_vec(),
        }
    }

    #[test]
    fn follows_the_service_and_ignores_other_apps() {
        let mut kept = services(&[]);
        assert_eq!(kept.apply(&[], &[app(10, "a.b")]), change(false, &[]));
        assert_eq!(
            kept.apply(&[], &[app(11, PANEL_SERVICE)]),
            change(true, &[])
        );
        assert_eq!(kept.apply(&[10], &[]), change(false, &[]));
        assert_eq!(kept.pids, HashSet::from([11]));
        assert_eq!(kept.apply(&[11], &[]), change(true, &[11]));
        assert!(kept.pids.is_empty() && !kept.rescan);
    }

    #[test]
    fn a_reused_pid_drops_the_old_observer() {
        // Reused by another service within one change: the PID stays, its observer goes.
        let mut kept = services(&[11]);
        assert_eq!(
            kept.apply(&[11], &[app(11, PANEL_SERVICE)]),
            change(true, &[11])
        );
        assert_eq!(kept.pids, HashSet::from([11]));
        // Reused by another app after the service's end was missed.
        assert_eq!(kept.apply(&[], &[app(11, "a.b")]), change(true, &[11]));
        assert!(kept.pids.is_empty());
    }

    #[test]
    fn an_unclear_change_asks_for_a_scan() {
        let mut kept = services(&[]);
        assert_eq!(kept.apply(&[], &[(10, None)]), change(false, &[]));
        assert!(kept.rescan);

        let mut kept = services(&[11]);
        assert_eq!(kept.apply(&[-1], &[]), change(true, &[]));
        assert!(kept.rescan);
        assert_eq!(kept.pids, HashSet::from([11]));

        // Nothing to lose without a service.
        let mut kept = services(&[]);
        assert_eq!(kept.apply(&[-1], &[]), change(false, &[]));
        assert!(!kept.rescan);
    }

    #[test]
    fn matches_a_scan_after_every_change() {
        let mut random = fastrand::Rng::with_seed(7);
        let mut running = BTreeMap::<i32, bool>::new();
        let mut kept = services(&[]);
        for _ in 0..20_000 {
            let mut removed = Vec::new();
            let mut added = Vec::new();
            for _ in 0..random.usize(1..4) {
                // Few PIDs, so that they are reused all the time.
                let pid = random.i32(1..200);
                if running.remove(&pid).is_some() {
                    removed.push(pid);
                }
                if random.bool() && !added.iter().any(|(other, _)| *other == pid) {
                    let service = random.u8(0..10) == 0;
                    running.insert(pid, service);
                    added.push(app(pid, if service { PANEL_SERVICE } else { "a.b" }));
                } else {
                    added.retain(|(other, _)| *other != pid);
                }
            }
            let before = kept.pids.clone();
            let change = kept.apply(&removed, &added);
            let scan: HashSet<_> = running
                .iter()
                .filter_map(|(pid, service)| service.then_some(*pid))
                .collect();
            assert_eq!(kept.pids, scan);
            assert!(change.changed || before == scan);
            assert!(
                before
                    .difference(&scan)
                    .all(|pid| change.ended.contains(pid))
            );
            assert!(!kept.rescan);
        }
    }
}
