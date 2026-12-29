use objc2_application_services::{AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString, CFType};
use std::ffi::CStr;

/// macOS 27.3 can let an app control only the apps that the user picks. `AXIsProcessTrusted`
/// then says yes after a single one, though event taps and posted keys, which Chord needs, stay
/// off. These constants, new in that version, ask about all apps instead.
struct AllApps {
    target_key: &'static CFString,
    all_applications: &'static CFString,
}

impl AllApps {
    fn find() -> Option<Self> {
        Some(Self {
            target_key: constant(c"kAXTrustedCheckOptionTargetBundleIdentifier")?,
            all_applications: constant(c"kAXTrustedCheckTargetAllApplications")?,
        })
    }
}

/// A string constant of the system that older versions of macOS don't have.
fn constant(name: &CStr) -> Option<&'static CFString> {
    // SAFETY: both names are `CFStringRef const` in AXUIElement.h, so the symbol, where there is
    // one, points at a string that lives as long as the process.
    unsafe {
        let symbol = libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()).cast::<*const CFString>();
        symbol.as_ref()?.as_ref()
    }
}

/// Whether this macOS keeps apps off its permission page until the user adds them there, and
/// shows no prompt of its own: 27.3 and later.
pub fn must_be_added_by_hand() -> bool {
    AllApps::find().is_some()
}

/// Whether Chord may control every app. With `prompt`, also asks for it if not: macOS shows its
/// prompt, or since 27.3 only lists Chord under "Recently Requested" on the permission page.
pub fn is_trusted(prompt: bool) -> bool {
    // SAFETY: a constant of the framework.
    let mut keys = vec![unsafe { kAXTrustedCheckOptionPrompt }];
    let mut values: Vec<&CFType> = vec![CFBoolean::new(prompt).as_ref()];
    if let Some(all_apps) = AllApps::find() {
        keys.push(all_apps.target_key);
        values.push(all_apps.all_applications.as_ref());
    }
    let options = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
    // SAFETY: the keys and the types of their values are those that AXUIElement.h names.
    unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_constant_this_macos_lacks_is_none() {
        assert!(constant(c"kAXTrustedCheckNoSuchConstant").is_none());
    }

    #[test]
    fn a_constant_is_read_as_its_string() {
        let prompt = constant(c"kAXTrustedCheckOptionPrompt").unwrap();
        assert_eq!(prompt.to_string(), "AXTrustedCheckOptionPrompt");
    }

    #[test]
    fn checking_without_a_prompt_works_on_this_macos() {
        is_trusted(false);
    }
}
