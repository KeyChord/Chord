//! Reads the window with keyboard focus. A completed chord reads its window ID once so
//! repetitions and loops keep targeting the same window when focus changes. The Hint Panel
//! reads the focused window's bounds to choose a display each time it appears.

#[cfg(not(target_os = "macos"))]
use tauri::AppHandle;

#[cfg(target_os = "macos")]
pub use macos::{focused_window_bounds, focused_window_id};

#[cfg(not(target_os = "macos"))]
pub fn focused_window_id(_handle: &AppHandle, _app_id: Option<&str>) -> Option<u32> {
    crate::desktop_platform::focused_window()
}

#[cfg(target_os = "macos")]
mod macos {
    use crate::app::desktop_app::running_apps_with_id;
    use objc2::rc::autoreleasepool;
    use objc2_application_services::{AXError, AXUIElement, AXValue, AXValueType};
    use objc2_core_foundation::{
        CFRetained, CFString, CFType, CGPoint, CGRect, CGSize, ConcreteType,
    };
    use std::ffi::c_void;
    use std::ptr::NonNull;
    use std::sync::OnceLock;
    use tauri::AppHandle;

    /// A busy application may still answer; one that takes longer has no target window.
    const MESSAGING_TIMEOUT_SECONDS: f32 = 1.0;
    /// The Hint Panel can fall back to the pointer when the focused app is slow to answer.
    const PANEL_MESSAGING_TIMEOUT_SECONDS: f32 = 0.030;

    type GetWindow = unsafe extern "C" fn(*const AXUIElement, *mut u32) -> AXError;

    fn window_number_getter() -> Option<GetWindow> {
        static GETTER: OnceLock<Option<GetWindow>> = OnceLock::new();
        *GETTER.get_or_init(|| {
            // SAFETY: resolve the known HIServices SPI ABI; never call a missing symbol.
            let symbol =
                unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"_AXUIElementGetWindow".as_ptr()) };
            (!symbol.is_null())
                .then(|| unsafe { std::mem::transmute::<*mut c_void, GetWindow>(symbol) })
        })
    }

    fn attribute<T: ConcreteType>(
        element: &AXUIElement,
        name: &'static str,
    ) -> Option<CFRetained<T>> {
        read_attribute(element, name).ok()
    }

    fn read_attribute<T: ConcreteType>(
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

    fn focused_application(system_timeout: Option<f32>) -> Option<CFRetained<AXUIElement>> {
        // AX is a fresh query; NSWorkspace.frontmostApplication can be stale off the main thread.
        let system = unsafe { AXUIElement::new_system_wide() };
        if let Some(timeout) = system_timeout {
            unsafe { system.set_messaging_timeout(timeout) };
        }
        attribute(&system, "AXFocusedApplication")
    }

    fn application(handle: &AppHandle, app_id: Option<&str>) -> Option<CFRetained<AXUIElement>> {
        let application = match app_id {
            // Window handlers resolve an app ID to its first running instance as well.
            Some(app_id) => {
                let pid = running_apps_with_id(handle, app_id)
                    .first()?
                    .processIdentifier();
                unsafe { AXUIElement::new_application(pid) }
            }
            None => focused_application(Some(MESSAGING_TIMEOUT_SECONDS))?,
        };
        unsafe { application.set_messaging_timeout(MESSAGING_TIMEOUT_SECONDS) };
        Some(application)
    }

    /// The focused, else main, window of `app_id`, or of the focused application when absent,
    /// as a Core Graphics window number. `None` when no window can be identified.
    pub fn focused_window_id(handle: &AppHandle, app_id: Option<&str>) -> Option<u32> {
        autoreleasepool(|_| window_id(&*application(handle, app_id)?))
    }

    fn window_id(application: &AXUIElement) -> Option<u32> {
        let get_window = window_number_getter()?;
        let window = match read_attribute::<AXUIElement>(application, "AXFocusedWindow") {
            Ok(window) => window,
            // It didn't answer in time, and asking again would wait as long once more.
            Err(AXError::CannotComplete) => return None,
            Err(_) => attribute(application, "AXMainWindow")?,
        };
        let mut id = 0;
        // SAFETY: the window element is retained for the call; `id` is live storage.
        let status = unsafe { get_window(&*window, &mut id) };
        (status == AXError::Success && id != 0).then_some(id)
    }

    /// Bounds in global screen points measured from the top left of the primary display.
    /// Call off the main thread, since the focused app has to reply over Accessibility.
    pub fn focused_window_bounds() -> Option<CGRect> {
        autoreleasepool(|_| {
            let application = focused_application(None)?;
            unsafe { application.set_messaging_timeout(PANEL_MESSAGING_TIMEOUT_SECONDS) };
            let window = attribute::<AXUIElement>(&application, "AXFocusedWindow")?;
            unsafe { window.set_messaging_timeout(PANEL_MESSAGING_TIMEOUT_SECONDS) };
            let position = attribute::<AXValue>(&window, "AXPosition")?;
            let size = attribute::<AXValue>(&window, "AXSize")?;
            let mut origin = CGPoint::ZERO;
            let mut dimensions = CGSize::ZERO;
            // SAFETY: the output pointers refer to live storage of the requested AXValue types.
            let valid = unsafe {
                position.value(AXValueType::CGPoint, NonNull::from(&mut origin).cast())
                    && size.value(AXValueType::CGSize, NonNull::from(&mut dimensions).cast())
            };
            valid.then_some(CGRect::new(origin, dimensions))
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::time::{Duration, Instant};

        /// An app without windows that this test starts, and that never comes to the front.
        struct Fixture(std::process::Child);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        #[test]
        #[ignore = "starts an app and stops it for seconds"]
        fn an_app_that_does_not_answer_is_asked_once() {
            let script = "ObjC.import('AppKit'); $.NSApplication.sharedApplication; \
                $.NSApp.setActivationPolicy(2); $.NSApp.run";
            let app = std::process::Command::new("/usr/bin/osascript")
                .args(["-l", "JavaScript", "-e", script])
                .spawn()
                .unwrap();
            let app = Fixture(app);
            let pid = app.0.id() as i32;
            std::thread::sleep(Duration::from_secs(4));
            assert_eq!(unsafe { libc::kill(pid, libc::SIGSTOP) }, 0);
            let element = unsafe { AXUIElement::new_application(pid) };
            unsafe { element.set_messaging_timeout(MESSAGING_TIMEOUT_SECONDS) };
            for _ in 0..3 {
                let started = Instant::now();
                let error = attribute::<AXUIElement>(&element, "AXFocusedWindow")
                    .or_else(|| attribute(&element, "AXMainWindow"));
                println!(
                    "both queries: {:?}, found: {}",
                    started.elapsed(),
                    error.is_some()
                );
                let started = Instant::now();
                assert_eq!(window_id(&element), None);
                let waited = started.elapsed();
                println!("window_id: {waited:?}");
                assert!(
                    waited > Duration::from_millis(900),
                    "the app wasn't stopped"
                );
                assert!(
                    waited < Duration::from_millis(1700),
                    "asked again after a timeout"
                );
            }
        }
    }
}
