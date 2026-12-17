//! One key press, sent to a single process or posted system-wide, for the built-in `chord`
//! module. The event carries its own modifiers: keys the user is holding are not part of it.

use crate::models::Key;
use anyhow::{Context, Result, bail, ensure};
use keycode::KeyMappingCode;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
    CGPreflightPostEventAccess,
};
use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// The key code of an event that stands for no key on any keyboard.
const NO_KEY: u16 = 0xFF;

/// Chord's keyboard tap passes events with this mark through untouched (see `tap.rs`).
const SYNTHETIC_EVENT_USER_DATA: i64 = 0xDEAD_BEEF;

/// Exactly one of `key`, `key_code` and `character` names the key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeyOptions {
    /// The process that receives the key. Without it the key is posted system-wide, which
    /// is what a hot key registered with the system needs.
    #[serde(default)]
    pub pid: Option<i32>,
    /// A key by name, as in a chord file's `shortcut`.
    #[serde(default)]
    pub key: Option<String>,
    /// A macOS virtual key code, including codes that no keyboard has.
    #[serde(default)]
    pub key_code: Option<u16>,
    /// A character carried in place of a key, for keymaps that match on the character.
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub modifiers: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeySpec {
    Named(Key),
    Code(u16),
    Character(char),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Modifiers {
    command: bool,
    control: bool,
    option: bool,
    shift: bool,
    function: bool,
}

impl Modifiers {
    /// Sets the modifier `key` stands for, or reports that it is an ordinary key.
    fn insert(&mut self, key: Key) -> bool {
        use KeyMappingCode::*;
        let held = match key.0 {
            MetaLeft | MetaRight => &mut self.command,
            ControlLeft | ControlRight => &mut self.control,
            AltLeft | AltRight => &mut self.option,
            ShiftLeft | ShiftRight => &mut self.shift,
            Fn => &mut self.function,
            _ => return false,
        };
        *held = true;
        true
    }
}

impl KeyOptions {
    fn key_spec(&self) -> Result<KeySpec> {
        match (&self.key, self.key_code, &self.character) {
            (Some(name), None, None) => {
                let key = Key::from_str(name)?;
                ensure!(
                    !Modifiers::default().insert(key),
                    "`key` must not be a modifier: {name}"
                );
                Ok(KeySpec::Named(key))
            }
            (None, Some(code), None) => Ok(KeySpec::Code(code)),
            (None, None, Some(text)) => {
                let mut characters = text.chars();
                match (characters.next(), characters.next()) {
                    (Some(character), None) => Ok(KeySpec::Character(character)),
                    _ => bail!("`character` must be exactly one character"),
                }
            }
            _ => bail!("give exactly one of `key`, `keyCode` and `character`"),
        }
    }

    fn modifier_set(&self) -> Result<Modifiers> {
        let mut modifiers = Modifiers::default();
        for name in &self.modifiers {
            let known = Key::from_str(name).is_ok_and(|key| modifiers.insert(key));
            ensure!(known, "unknown modifier: {name}");
        }
        Ok(modifiers)
    }
}

/// What the system puts on a key itself (function key, keypad) stays: a hot key on F13 only
/// matches with it. Only the modifiers are replaced.
fn event_flags(own: CGEventFlags, modifiers: Modifiers) -> CGEventFlags {
    let mut flags = own
        - (CGEventFlags::MaskCommand
            | CGEventFlags::MaskControl
            | CGEventFlags::MaskAlternate
            | CGEventFlags::MaskShift
            | CGEventFlags::MaskAlphaShift);
    for (held, flag) in [
        (modifiers.command, CGEventFlags::MaskCommand),
        (modifiers.control, CGEventFlags::MaskControl),
        (modifiers.option, CGEventFlags::MaskAlternate),
        (modifiers.shift, CGEventFlags::MaskShift),
        (modifiers.function, CGEventFlags::MaskSecondaryFn),
    ] {
        if held {
            flags |= flag;
        }
    }
    flags
}

fn key_event(
    source: &CGEventSource,
    code: u16,
    down: bool,
    modifiers: Modifiers,
    text: Option<&[u16]>,
) -> Result<CFRetained<CGEvent>> {
    let event = CGEvent::new_keyboard_event(Some(source), code, down)
        .context("could not create a key event")?;
    CGEvent::set_flags(
        Some(&event),
        event_flags(CGEvent::flags(Some(&event)), modifiers),
    );
    CGEvent::set_integer_value_field(
        Some(&event),
        CGEventField::EventSourceUserData,
        SYNTHETIC_EVENT_USER_DATA,
    );
    if let Some(text) = text {
        // SAFETY: `text` is live for the call, which copies `text.len()` UTF-16 units.
        unsafe {
            CGEvent::keyboard_set_unicode_string(Some(&event), text.len() as _, text.as_ptr())
        };
    }
    Ok(event)
}

/// Presses and releases the key once.
pub fn send_key(options: &KeyOptions) -> Result<()> {
    let spec = options.key_spec()?;
    let modifiers = options.modifier_set()?;
    if let Some(pid) = options.pid {
        ensure!(pid > 0, "invalid process ID: {pid}");
        // SAFETY: signal 0 delivers nothing; it only reports whether the process exists.
        let exists = unsafe { libc::kill(pid, 0) } == 0
            || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
        ensure!(exists, "no process with ID {pid}");
    }
    ensure!(
        CGPreflightPostEventAccess(),
        "Accessibility permission is required to send keys"
    );
    let mut units = [0; 2];
    let (code, text) = match spec {
        KeySpec::Named(key) => (mac_keycode::Key::try_from(key)? as u16, None),
        KeySpec::Code(code) => (code, None),
        KeySpec::Character(character) => (NO_KEY, Some(&*character.encode_utf16(&mut units))),
    };
    // A private source knows nothing of the keys the user is holding.
    let source = CGEventSource::new(CGEventSourceStateID::Private)
        .context("could not create a key event source")?;
    // The release exists before anything is posted, so a failure cannot leave the key down.
    let down = key_event(&source, code, true, modifiers, text)?;
    let up = key_event(&source, code, false, modifiers, text)?;
    for event in [&down, &up] {
        match options.pid {
            Some(pid) => CGEvent::post_to_pid(pid, Some(event)),
            None => CGEvent::post(CGEventTapLocation::SessionEventTap, Some(event)),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(json: serde_json::Value) -> KeyOptions {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn exactly_one_of_key_key_code_and_character_names_the_key() {
        use KeyMappingCode::KeyD;
        assert_eq!(
            options(serde_json::json!({ "key": "d" }))
                .key_spec()
                .unwrap(),
            KeySpec::Named(Key(KeyD))
        );
        assert_eq!(
            options(serde_json::json!({ "keyCode": 200 }))
                .key_spec()
                .unwrap(),
            KeySpec::Code(200)
        );
        assert_eq!(
            options(serde_json::json!({ "character": "\u{E000}" }))
                .key_spec()
                .unwrap(),
            KeySpec::Character('\u{E000}')
        );
        for invalid in [
            serde_json::json!({}),
            serde_json::json!({ "key": "d", "keyCode": 2 }),
            serde_json::json!({ "keyCode": 2, "character": "d" }),
            serde_json::json!({ "character": "" }),
            serde_json::json!({ "character": "ab" }),
            serde_json::json!({ "key": "cmd" }),
            serde_json::json!({ "key": "no-such-key" }),
        ] {
            assert!(options(invalid.clone()).key_spec().is_err(), "{invalid}");
        }
    }

    #[test]
    fn a_character_outside_the_basic_plane_is_still_one_character() {
        assert_eq!(
            options(serde_json::json!({ "character": "\u{F0000}" }))
                .key_spec()
                .unwrap(),
            KeySpec::Character('\u{F0000}')
        );
    }

    #[test]
    fn modifiers_take_the_names_a_shortcut_takes_and_nothing_else() {
        let modifiers = options(serde_json::json!({
            "keyCode": 13,
            "modifiers": ["cmd", "option", "ctrl", "shift"],
        }))
        .modifier_set()
        .unwrap();
        assert_eq!(
            modifiers,
            Modifiers {
                command: true,
                control: true,
                option: true,
                shift: true,
                function: false,
            }
        );
        assert_eq!(
            options(serde_json::json!({ "keyCode": 13 }))
                .modifier_set()
                .unwrap(),
            Modifiers::default()
        );
        for invalid in ["d", "hyper", ""] {
            let options = options(serde_json::json!({ "keyCode": 13, "modifiers": [invalid] }));
            assert!(options.modifier_set().is_err(), "{invalid}");
        }
    }

    #[test]
    fn options_reject_unknown_fields_and_key_codes_out_of_range() {
        for invalid in [
            serde_json::json!({ "key": "d", "windowId": 1 }),
            serde_json::json!({ "keyCode": 65536 }),
            serde_json::json!({ "keyCode": -1 }),
            serde_json::json!({ "keyCode": 1.5 }),
        ] {
            assert!(
                serde_json::from_value::<KeyOptions>(invalid.clone()).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn a_key_keeps_its_own_flags_and_takes_only_the_modifiers_asked_for() {
        // What macOS puts on F13, plus a Shift the event must not inherit.
        let own =
            CGEventFlags(0x2000_0000) | CGEventFlags::MaskSecondaryFn | CGEventFlags::MaskShift;
        let flags = event_flags(
            own,
            Modifiers {
                control: true,
                option: true,
                ..Modifiers::default()
            },
        );
        assert_eq!(
            flags,
            CGEventFlags(0x2000_0000)
                | CGEventFlags::MaskSecondaryFn
                | CGEventFlags::MaskControl
                | CGEventFlags::MaskAlternate
        );
        assert_eq!(
            event_flags(CGEventFlags(0), Modifiers::default()),
            CGEventFlags(0)
        );
    }

    #[test]
    fn a_process_that_does_not_exist_is_refused_before_anything_is_posted() {
        let error = send_key(&options(serde_json::json!({ "pid": 0, "key": "d" }))).unwrap_err();
        assert!(error.to_string().contains("invalid process ID"), "{error}");
        // PID_MAX on macOS is 99998.
        let error = send_key(&options(
            serde_json::json!({ "pid": 2_000_000, "key": "d" }),
        ))
        .unwrap_err();
        assert!(error.to_string().contains("no process with ID"), "{error}");
    }
}
