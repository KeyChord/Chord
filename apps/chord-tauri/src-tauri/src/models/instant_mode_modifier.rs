use crate::models::{ChordKeyboardEvent, Key};
use keycode::KeyMappingCode;
use serde::{Deserialize, Serialize};
use typeshare::typeshare;

/// The modifier held for Instant Mode: with a global prefix locked, each key pressed
/// while it is held runs the prefix and that key at once. Chosen in Settings.
#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InstantModeModifier {
    /// Command on macOS, Super or the Windows key elsewhere.
    Meta,
    Shift,
    /// Option on macOS.
    Alt,
    Control,
}

/// Command on macOS. Elsewhere Ctrl, the key that plays Command's part there: Windows
/// keeps Win+L for itself, so a prefix with `l` would lock the screen.
impl Default for InstantModeModifier {
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            Self::Meta
        } else {
            Self::Control
        }
    }
}

impl InstantModeModifier {
    /// The left and right keys of this modifier.
    pub fn keys(self) -> [Key; 2] {
        use KeyMappingCode::*;
        let (left, right) = match self {
            Self::Meta => (MetaLeft, MetaRight),
            Self::Shift => (ShiftLeft, ShiftRight),
            Self::Alt => (AltLeft, AltRight),
            Self::Control => (ControlLeft, ControlRight),
        };
        [Key(left), Key(right)]
    }

    pub fn is_key(self, key: &Key) -> bool {
        self.keys().contains(key)
    }

    /// Either key of this modifier is held during `event`.
    pub fn is_held(self, event: &ChordKeyboardEvent) -> bool {
        match self {
            Self::Meta => event.meta_key,
            Self::Shift => event.shift_key,
            Self::Alt => event.alt_key,
            Self::Control => event.ctrl_key,
        }
    }

    /// A modifier besides this one is held during `event`, which makes it another combination.
    pub fn others_held(self, event: &ChordKeyboardEvent) -> bool {
        [Self::Meta, Self::Shift, Self::Alt, Self::Control]
            .into_iter()
            .any(|other| other != self && other.is_held(event))
    }
}

/// Starting a chord with the Instant Mode key and Push alone, as Command+Space: the chord
/// is in Instant Mode from its first key and, like any chord, ends when Push comes up.
/// The thumbs hold the two keys and the other fingers are free for the chord; lifting
/// the Instant Mode key with Push still down buffers keys as usual.
#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstantActivation {
    pub enabled: bool,
    /// Push is held back, and the chord starts only when another key follows it with
    /// the Instant Mode key held. Releasing Push first, or pressing a key without the
    /// Instant Mode key, gives the focused app the keys as they were typed:
    /// Command+Space still opens Spotlight, and Shift+Space still types a space.
    pub require_key: bool,
}

/// Off, as it takes over a shortcut the system or the person may use. Once on, a key
/// has to follow, so only a deliberate gesture starts a chord.
impl Default for InstantActivation {
    fn default() -> Self {
        Self {
            enabled: false,
            require_key: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::KeyEvent;

    #[test]
    fn saved_names_round_trip_and_the_default_follows_the_platform() {
        for (value, modifier) in [
            ("meta", InstantModeModifier::Meta),
            ("shift", InstantModeModifier::Shift),
            ("alt", InstantModeModifier::Alt),
            ("control", InstantModeModifier::Control),
        ] {
            let saved = serde_json::to_value(modifier).unwrap();
            assert_eq!(saved, value);
            assert_eq!(
                serde_json::from_value::<InstantModeModifier>(saved).unwrap(),
                modifier
            );
        }
        assert_eq!(
            InstantModeModifier::default(),
            if cfg!(target_os = "macos") {
                InstantModeModifier::Meta
            } else {
                InstantModeModifier::Control
            }
        );
    }

    #[test]
    fn held_and_other_modifiers_come_from_the_held_keys() {
        use KeyMappingCode::*;
        let event = |held: &[KeyMappingCode]| {
            let held: Vec<_> = held.iter().copied().map(Key).collect();
            ChordKeyboardEvent::new(&KeyEvent::Press(Key(KeyA)), &held, false)
        };
        let meta = InstantModeModifier::Meta;
        assert!(meta.is_held(&event(&[MetaRight])));
        assert!(!meta.others_held(&event(&[MetaLeft])));
        assert!(meta.others_held(&event(&[MetaLeft, ShiftLeft])));
        assert!(!meta.is_held(&event(&[ShiftLeft])));
        let shift = InstantModeModifier::Shift;
        assert!(shift.is_held(&event(&[ShiftRight])));
        assert!(shift.others_held(&event(&[ShiftLeft, MetaLeft])));
        assert!(shift.is_key(&Key(ShiftRight)) && !shift.is_key(&Key(MetaLeft)));
    }
}
