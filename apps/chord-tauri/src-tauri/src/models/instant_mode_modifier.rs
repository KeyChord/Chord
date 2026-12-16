use crate::models::Key;
use keycode::KeyMappingCode;
use serde::{Deserialize, Serialize};
use typeshare::typeshare;

/// The modifier that starts Instant Mode: pressed with Leader (Caps Lock+Command) it
/// starts a chord in Instant Mode, and pressed during a chord (Caps Lock+Space, then
/// Command) it switches the chord to it. It then takes over from Push: each key pressed
/// while it is held runs at once, after the locked first key if there is one, and
/// lifting it ends the chord. Holding Push (Space) meanwhile buffers keys, which run
/// when Push comes up. Chosen in Settings. Either side of a modifier, or only one: the
/// other side then stays an ordinary modifier, so Left Command shortcuts keep working.
#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InstantModeModifier {
    /// Command on macOS, Super or the Windows key elsewhere, either side.
    Meta,
    MetaLeft,
    MetaRight,
    Shift,
    ShiftLeft,
    ShiftRight,
    /// Option on macOS.
    Alt,
    AltLeft,
    AltRight,
    Control,
    ControlLeft,
    ControlRight,
}

/// Right Command on macOS, leaving Left Command to the shortcuts it is used for. Elsewhere
/// Right Ctrl, the key that plays Command's part there: Windows keeps Win+L for itself,
/// so a prefix with `l` would lock the screen.
impl Default for InstantModeModifier {
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            Self::MetaRight
        } else {
            Self::ControlRight
        }
    }
}

impl InstantModeModifier {
    /// The keys that count as this modifier: one side, or both.
    pub fn keys(self) -> &'static [Key] {
        use KeyMappingCode::*;
        match self {
            Self::Meta => &[Key(MetaLeft), Key(MetaRight)],
            Self::MetaLeft => &[Key(MetaLeft)],
            Self::MetaRight => &[Key(MetaRight)],
            Self::Shift => &[Key(ShiftLeft), Key(ShiftRight)],
            Self::ShiftLeft => &[Key(ShiftLeft)],
            Self::ShiftRight => &[Key(ShiftRight)],
            Self::Alt => &[Key(AltLeft), Key(AltRight)],
            Self::AltLeft => &[Key(AltLeft)],
            Self::AltRight => &[Key(AltRight)],
            Self::Control => &[Key(ControlLeft), Key(ControlRight)],
            Self::ControlLeft => &[Key(ControlLeft)],
            Self::ControlRight => &[Key(ControlRight)],
        }
    }

    pub fn is_key(self, key: &Key) -> bool {
        self.keys().contains(key)
    }

    /// A key of this modifier is among `held`.
    pub fn is_held<'a>(self, held: impl IntoIterator<Item = &'a Key>) -> bool {
        held.into_iter().any(|key| self.is_key(key))
    }

    /// A modifier besides this one is among `held`, which makes it another combination.
    /// The other side of a one-sided Instant Mode key counts as another modifier.
    pub fn others_held<'a>(self, held: impl IntoIterator<Item = &'a Key>) -> bool {
        held.into_iter()
            .any(|key| SIDED_MODIFIERS.contains(key) && !self.is_key(key))
    }
}

/// Shift, Control, Command and Option on both sides; not Fn.
const SIDED_MODIFIERS: [Key; 8] = {
    use KeyMappingCode::*;
    [
        Key(ShiftLeft),
        Key(ShiftRight),
        Key(ControlLeft),
        Key(ControlRight),
        Key(MetaLeft),
        Key(MetaRight),
        Key(AltLeft),
        Key(AltRight),
    ]
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_names_round_trip_and_the_default_follows_the_platform() {
        use InstantModeModifier::*;
        for (value, modifier) in [
            ("meta", Meta),
            ("meta-left", MetaLeft),
            ("meta-right", MetaRight),
            ("shift", Shift),
            ("shift-left", ShiftLeft),
            ("shift-right", ShiftRight),
            ("alt", Alt),
            ("alt-left", AltLeft),
            ("alt-right", AltRight),
            ("control", Control),
            ("control-left", ControlLeft),
            ("control-right", ControlRight),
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
                MetaRight
            } else {
                ControlRight
            }
        );
    }

    #[test]
    fn held_and_other_modifiers_come_from_the_held_keys() {
        use KeyMappingCode::*;
        let held = |codes: &[KeyMappingCode]| codes.iter().copied().map(Key).collect::<Vec<_>>();
        let meta = InstantModeModifier::Meta;
        assert!(meta.is_held(&held(&[MetaRight])));
        assert!(!meta.others_held(&held(&[MetaLeft, KeyA])));
        assert!(meta.others_held(&held(&[MetaLeft, ShiftLeft])));
        assert!(!meta.is_held(&held(&[ShiftLeft])));
        assert!(!meta.others_held(&held(&[MetaLeft, Fn])));
        let shift = InstantModeModifier::Shift;
        assert!(shift.is_held(&held(&[ShiftRight])));
        assert!(shift.others_held(&held(&[ShiftLeft, MetaLeft])));
        assert!(shift.is_key(&Key(ShiftRight)) && !shift.is_key(&Key(MetaLeft)));
    }

    #[test]
    fn a_one_sided_key_leaves_the_other_side_an_ordinary_modifier() {
        use KeyMappingCode::*;
        let held = |codes: &[KeyMappingCode]| codes.iter().copied().map(Key).collect::<Vec<_>>();
        let right = InstantModeModifier::MetaRight;
        assert!(right.is_key(&Key(MetaRight)) && !right.is_key(&Key(MetaLeft)));
        assert!(right.is_held(&held(&[MetaRight])));
        assert!(!right.is_held(&held(&[MetaLeft])));
        assert!(right.others_held(&held(&[MetaLeft])));
        assert!(right.others_held(&held(&[MetaRight, MetaLeft])));
        assert!(!right.others_held(&held(&[MetaRight])));
    }
}
