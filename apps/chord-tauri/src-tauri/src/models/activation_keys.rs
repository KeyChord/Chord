use crate::models::Key;
use anyhow::{Result, anyhow, ensure};
use keycode::KeyMappingCode::{self, *};
use serde::{Deserialize, Serialize};
use typeshare::typeshare;

#[typeshare]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CapsActivationMode {
    #[default]
    Automatic,
    Hold,
    Timed,
}

#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapsActivation {
    pub mode: CapsActivationMode,
    pub window_ms: u32,
}

impl CapsActivation {
    pub const WINDOW_MS: std::ops::RangeInclusive<u32> = 1..=5000;

    pub fn new(mode: CapsActivationMode, window_ms: u32) -> Result<Self> {
        ensure!(
            Self::WINDOW_MS.contains(&window_ms),
            "The Caps Lock activation window must be between 1 and 5000 ms"
        );
        Ok(Self { mode, window_ms })
    }
}

impl Default for CapsActivation {
    fn default() -> Self {
        Self {
            mode: CapsActivationMode::Automatic,
            window_ms: 750,
        }
    }
}

/// The physical keys that start a chord: Push pressed while Leader is held. Every
/// chord starts with Leader. Leader with the Instant Mode key starts one in Instant
/// Mode instead (see `InstantModeModifier`).
#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ActivationKeyCodes")]
pub struct ActivationKeys {
    pub leader: Key,
    pub push: Key,
}

impl Default for ActivationKeys {
    fn default() -> Self {
        Self {
            leader: Key(CapsLock),
            push: Key(Space),
        }
    }
}

impl ActivationKeys {
    /// The activation shown in native shortcut labels and hints.
    pub fn label(self) -> String {
        format!("{} + {}", self.leader.label(), self.push.label())
    }

    pub fn parse(leader: &str, push: &str) -> Result<Self> {
        let leader = activation_key(leader, "Leader")?;
        let push = activation_key(push, "Push")?;
        ensure!(leader != push, "Leader and Push must be different keys");
        Ok(Self { leader, push })
    }

    /// Whether a physical KeyboardEvent.code can be bound as Leader or Push.
    pub fn supports(code: &str) -> bool {
        activation_key(code, "Push").is_ok()
    }
}

/// A binding saved without a Leader, from the versions that let Push start a chord
/// alone, fails to load and falls back to the default.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActivationKeyCodes {
    leader: String,
    push: String,
}

impl TryFrom<ActivationKeyCodes> for ActivationKeys {
    type Error = anyhow::Error;

    fn try_from(codes: ActivationKeyCodes) -> Result<Self> {
        Self::parse(&codes.leader, &codes.push)
    }
}

fn activation_key(code: &str, role: &str) -> Result<Key> {
    // Key's chord/shortcut parser also accepts layout-dependent characters and aliases.
    // Bindings use only physical KeyboardEvent.code names with down *and* up on this backend.
    let error = || anyhow!("Unsupported {role} key: {code:?}");
    let key = Key(code.parse::<KeyMappingCode>().map_err(|_| error())?);
    // macOS reports the physical Fn/Globe key, uses F20 for the Caps remap, and has
    // no native codes for F21–F24. PC laptop firmware typically handles Fn itself.
    let platform_key = if cfg!(target_os = "macos") {
        key.0 == Fn
    } else {
        matches!(key.0, F20 | F21 | F22 | F23 | F24)
    };
    if platform_key
        || key.is_letter()
        || key.is_digit()
        || matches!(
            key.0,
            CapsLock
                | Space
                | ShiftLeft
                | ShiftRight
                | ControlLeft
                | ControlRight
                | AltLeft
                | AltRight
                | MetaLeft
                | MetaRight
                | Backquote
                | Minus
                | Equal
                | BracketLeft
                | BracketRight
                | Backslash
                | IntlBackslash
                | Semicolon
                | Quote
                | Comma
                | Period
                | Slash
                | Enter
                | Escape
                | Backspace
                | Tab
                | Insert
                | Delete
                | Home
                | End
                | PageUp
                | PageDown
                | ArrowLeft
                | ArrowRight
                | ArrowUp
                | ArrowDown
                | F1
                | F2
                | F3
                | F4
                | F5
                | F6
                | F7
                | F8
                | F9
                | F10
                | F11
                | F12
                | F13
                | F14
                | F15
                | F16
                | F17
                | F18
                | F19
                | Numpad0
                | Numpad1
                | Numpad2
                | Numpad3
                | Numpad4
                | Numpad5
                | Numpad6
                | Numpad7
                | Numpad8
                | Numpad9
                | NumpadDecimal
                | NumpadMultiply
                | NumpadAdd
                | NumpadDivide
                | NumpadEnter
                | NumpadSubtract
                | NumpadEqual
        )
    {
        Ok(key)
    } else {
        Err(error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json, to_value};

    #[test]
    fn caps_activation_window_is_positive_and_bounded() {
        let default = CapsActivation::default();
        assert_eq!(default.mode, CapsActivationMode::Automatic);
        assert_eq!(default.window_ms, 750);
        for invalid in [0, 5001, u32::MAX] {
            assert!(CapsActivation::new(CapsActivationMode::Automatic, invalid).is_err());
        }
    }

    #[test]
    fn physical_codes_round_trip() {
        for (keys, value) in [
            (
                ActivationKeys::default(),
                json!({"leader":"CapsLock", "push":"Space"}),
            ),
            (
                ActivationKeys::parse("ShiftRight", "KeyJ").unwrap(),
                json!({"leader":"ShiftRight", "push":"KeyJ"}),
            ),
        ] {
            assert_eq!(to_value(keys).unwrap(), value);
            assert_eq!(from_value::<ActivationKeys>(value).unwrap(), keys);
        }
    }

    #[test]
    fn rejects_duplicate_keys_aliases_and_unobservable_codes_in_both_roles() {
        assert!(ActivationKeys::parse("Space", "Space").is_err());
        for code in [
            "",
            "?",
            "space",
            "a",
            "Shift",
            "Unidentified",
            "MediaPlayPause",
            "Power",
        ] {
            assert!(ActivationKeys::parse(code, "Space").is_err(), "{code}");
            assert!(ActivationKeys::parse("CapsLock", code).is_err(), "{code}");
        }
        for value in [
            json!(null),
            json!({"leader":"CapsLock"}),
            json!({"leader":null,"push":"NumpadEnter"}),
            json!({"push":"NumpadEnter"}),
            json!({"push":null}),
            json!({"leader":42,"push":"Space"}),
            json!({"leader":"Space","push":"Space"}),
            json!({"leedr":"ShiftRight","push":"KeyZ"}),
        ] {
            assert!(from_value::<ActivationKeys>(value).is_err());
        }
    }

    #[test]
    fn platform_function_keys_match_native_capture() {
        for code in ["Fn", "F20", "F21", "F22", "F23", "F24"] {
            let observable = (code == "Fn") == cfg!(target_os = "macos");
            assert_eq!(
                ActivationKeys::parse(code, "Space").is_ok(),
                observable,
                "{code}"
            );
            assert_eq!(
                ActivationKeys::parse("CapsLock", code).is_ok(),
                observable,
                "{code}"
            );
        }
    }
}
