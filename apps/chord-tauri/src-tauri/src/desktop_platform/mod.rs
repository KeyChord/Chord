use crate::models::{AppKeyboardState, KeyEvent, SimulatedShortcutAction};
use anyhow::Result;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(crate) use linux::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DesktopProcess {
    pub pid: u32,
    pub executable: String,
    pub window_class: Option<String>,
}

pub(crate) fn simulate_keys(
    actions: &[SimulatedShortcutAction],
    keyboard: &AppKeyboardState,
) -> Result<()> {
    if actions.is_empty() {
        return Ok(());
    }
    // Two runners must not observe or restore each other's temporary key ups.
    static SIMULATION: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _simulation = SIMULATION.lock();
    crate::app::chord_runner::simulate_with_modifiers(
        actions,
        &held_modifier_keys(),
        |key| keyboard.physical().press(key),
        inject_key,
    )
}

pub(crate) type KeyFilter = dyn FnMut(KeyEvent, bool) -> bool + 'static;
pub(crate) type Ready = dyn Fn() + 'static;

fn running(stop: &AtomicBool) -> bool {
    !stop.load(std::sync::atomic::Ordering::Acquire)
}

pub(crate) fn installed_app(id: String, name: String) -> crate::api::InstalledApp {
    crate::api::InstalledApp {
        bundle_id: id,
        name,
        in_dock: false,
    }
}

/// Chord doesn't read app icons on this platform; pages show a placeholder instead.
pub(crate) fn app_icon(_app_id: &str) -> Option<String> {
    None
}

pub(crate) fn executable_id(name: &str) -> String {
    // An application ID maps back to path components. Escape punctuation that
    // would introduce extra components or an invalid Windows filename.
    let name = name.to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    let mut id = String::from("executable.");
    for byte in name.bytes() {
        match byte {
            b'a'..=b'z' | b'0'..=b'9' | b'-' => id.push(char::from(byte)),
            _ => {
                use std::fmt::Write;
                let _ = write!(id, "_{byte:02x}");
            }
        }
    }
    id
}

pub(crate) fn executable_name(path: PathBuf) -> Option<String> {
    Some(path.file_name()?.to_string_lossy().into_owned())
}
