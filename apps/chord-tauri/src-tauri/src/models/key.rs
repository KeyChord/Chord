use anyhow::Result;
use derive_more::Display;
use keycode::KeyMappingCode;
use keycode::KeyMappingCode::*;
use std::str::FromStr;
use typeshare::typeshare;

/// Text notation for keys without a sequence character.
pub(crate) const SPECIAL_KEY_SEQUENCES: [(&str, KeyMappingCode); 5] = [
    (r"\up", ArrowUp),
    (r"\left", ArrowLeft),
    (r"\down", ArrowDown),
    (r"\right", ArrowRight),
    (r"\n", Enter),
];

/// The characters each key types on a US layout, without and with Shift.
const KEY_CHARACTERS: [(KeyMappingCode, char, char); 47] = [
    (KeyA, 'a', 'A'),
    (KeyB, 'b', 'B'),
    (KeyC, 'c', 'C'),
    (KeyD, 'd', 'D'),
    (KeyE, 'e', 'E'),
    (KeyF, 'f', 'F'),
    (KeyG, 'g', 'G'),
    (KeyH, 'h', 'H'),
    (KeyI, 'i', 'I'),
    (KeyJ, 'j', 'J'),
    (KeyK, 'k', 'K'),
    (KeyL, 'l', 'L'),
    (KeyM, 'm', 'M'),
    (KeyN, 'n', 'N'),
    (KeyO, 'o', 'O'),
    (KeyP, 'p', 'P'),
    (KeyQ, 'q', 'Q'),
    (KeyR, 'r', 'R'),
    (KeyS, 's', 'S'),
    (KeyT, 't', 'T'),
    (KeyU, 'u', 'U'),
    (KeyV, 'v', 'V'),
    (KeyW, 'w', 'W'),
    (KeyX, 'x', 'X'),
    (KeyY, 'y', 'Y'),
    (KeyZ, 'z', 'Z'),
    (Backquote, '`', '~'),
    (Digit1, '1', '!'),
    (Digit2, '2', '@'),
    (Digit3, '3', '#'),
    (Digit4, '4', '$'),
    (Digit5, '5', '%'),
    (Digit6, '6', '^'),
    (Digit7, '7', '&'),
    (Digit8, '8', '*'),
    (Digit9, '9', '('),
    (Digit0, '0', ')'),
    (Minus, '-', '_'),
    (Equal, '=', '+'),
    (BracketLeft, '[', '{'),
    (BracketRight, ']', '}'),
    (Backslash, '\\', '|'),
    (Semicolon, ';', ':'),
    (Quote, '\'', '"'),
    (Comma, ',', '<'),
    (Period, '.', '>'),
    (Slash, '/', '?'),
];

#[derive(Debug, PartialEq)]
pub enum KeyEvent {
    Press(Key),
    Release(Key),
}

/// Physical input sampled before it is queued for the controller.
#[derive(Debug)]
pub struct CapturedKeyEvent {
    pub event: KeyEvent,
    pub activation_keys: crate::models::ActivationKeys,
    /// The modifiers held once this event is applied, including modifier keys used as
    /// roles: what the physical keyboard holds, which the chord follows (see
    /// `SessionKeys::follow_modifiers`).
    pub held_modifiers: Vec<Key>,
    /// A timed physical Caps tap can finish before the gesture starts.
    pub(crate) caps_lock_before_leader: Option<bool>,
    pub(crate) activates: bool,
    /// This press of the Instant Mode key takes over from Push: with Leader it starts
    /// the chord in Instant Mode, and during a chord it switches the chord to it (see
    /// `InstantModeModifier`). The chord then ends when this key comes up.
    pub(crate) instant: Option<crate::models::InstantModeModifier>,
    /// Identifies the gesture even if the controller is several gestures behind.
    pub(crate) gesture: u64,
    pub(crate) may_edit_quote: bool,
}

impl CapturedKeyEvent {
    pub fn activates_chord_mode(&self) -> bool {
        self.activates
    }
}

#[derive(Debug, PartialEq)]
pub enum KeyEventAction {
    Consume,
    Forward,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyCombination {
    pub key: Key,
    pub modifiers: KeyCombinationModifiers,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyCombinationModifiers {
    pub alt: bool,
    pub ctrl: bool,
    pub meta: bool,
    pub shift: bool,
}

impl KeyCombination {
    pub fn serialize(&self) -> String {
        let mut parts: Vec<String> = Vec::new();

        // Sorted alphabetically for storage stability
        if self.modifiers.alt {
            parts.push(AltLeft.to_string());
        }
        if self.modifiers.ctrl {
            parts.push(ControlLeft.to_string());
        }
        if self.modifiers.meta {
            parts.push(MetaLeft.to_string());
        }
        if self.modifiers.shift {
            parts.push(ShiftLeft.to_string());
        }

        let key = self.key.0.to_string();
        parts.push(key);

        parts.join("+")
    }
}

#[typeshare(serialized_as = "String")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display)]
pub struct Key(pub KeyMappingCode);

impl serde::Serialize for Key {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.0.to_string().serialize(serializer)
    }
}

impl Key {
    /// A physical key's name in native shortcut labels.
    pub fn label(self) -> String {
        if let Some(character) = self.to_char(false) {
            return character.to_ascii_uppercase().to_string();
        }
        let code = self.0.to_string();
        for side in ["Left", "Right"] {
            if let Some(modifier) = code.strip_suffix(side) {
                let name = match modifier {
                    "Meta" if cfg!(target_os = "macos") => "Command",
                    "Meta" if cfg!(windows) => "Windows",
                    "Meta" => "Super",
                    "Alt" if cfg!(target_os = "macos") => "Option",
                    "Alt" | "Control" | "Shift" => modifier,
                    _ => continue,
                };
                return format!("{side} {name}");
            }
        }
        let mut label = String::new();
        for ch in code.chars() {
            if !label.is_empty() && ch.is_ascii_uppercase() {
                label.push(' ');
            }
            label.push(ch);
        }
        label
    }

    pub const MODIFIERS: [Self; 9] = [
        Key(ShiftLeft),
        Key(ShiftRight),
        Key(ControlLeft),
        Key(ControlRight),
        Key(MetaLeft),
        Key(MetaRight),
        Key(AltLeft),
        Key(AltRight),
        Key(Fn),
    ];

    pub fn is_digit(&self) -> bool {
        matches!(
            self.0,
            Digit1 | Digit2 | Digit3 | Digit4 | Digit5 | Digit6 | Digit7 | Digit8 | Digit9 | Digit0
        )
    }

    pub fn is_letter(&self) -> bool {
        self.to_char(false).is_some_and(|c| c.is_ascii_lowercase())
    }

    pub fn to_char(&self, shift: bool) -> Option<char> {
        KEY_CHARACTERS
            .iter()
            .find(|(code, ..)| *code == self.0)
            .map(|&(_, plain, shifted)| if shift { shifted } else { plain })
    }

    /// The character this key types on a US layout, including whitespace keys.
    pub fn text_char(&self, shift: bool) -> Option<char> {
        match self.0 {
            Space => Some(' '),
            Enter => Some('\n'),
            Tab => Some('\t'),
            _ => self.to_char(shift),
        }
    }

    /// The key and Shift state that type `character` on a US layout.
    pub fn for_text_char(character: char) -> Option<(Self, bool)> {
        let (code, shift) = match character {
            ' ' => (Space, false),
            '\n' => (Enter, false),
            '\t' => (Tab, false),
            _ => KEY_CHARACTERS
                .iter()
                .find(|(_, plain, shifted)| [*plain, *shifted].contains(&character))
                .map(|&(code, plain, _)| (code, character != plain))?,
        };
        Some((Self(code), shift))
    }

    pub fn to_sequence_char(&self) -> Option<char> {
        self.to_char(false)
    }

    pub fn serialize_sequence(sequence: &[Key]) -> Option<String> {
        let mut result = String::new();
        for key in sequence {
            match SPECIAL_KEY_SEQUENCES
                .iter()
                .find(|(_, code)| *code == key.0)
            {
                Some((token, _)) => result.push_str(token),
                None => result.push(key.to_sequence_char()?),
            }
        }
        Some(result)
    }

    pub(crate) fn validate_sequence_escapes(sequence: &str) -> Result<()> {
        let mut remaining = sequence;
        while let Some(index) = remaining.find('\\') {
            remaining = &remaining[index..];
            let length = SPECIAL_KEY_SEQUENCES
                .iter()
                .find(|(token, _)| remaining.starts_with(token))
                .map(|(token, _)| token.len())
                .or_else(|| super::parse_text_macro_reference(remaining).map(|(_, length)| length))
                .ok_or_else(|| anyhow::anyhow!(
                    "invalid special-key escape in chord sequence {sequence:?}: expected \\up, \\left, \\down, \\right, \\n, \\1–\\9, or \\<name>="
                ))?;
            remaining = &remaining[length..];
        }
        Ok(())
    }

    pub fn parse_sequence(sequence: &str) -> Result<Vec<Key>> {
        Self::validate_sequence_escapes(sequence)?;
        let mut keys = Vec::new();
        let mut remaining = sequence;
        while !remaining.is_empty() {
            if let Some((token, key)) = SPECIAL_KEY_SEQUENCES
                .into_iter()
                .find(|(token, _)| remaining.starts_with(token))
            {
                keys.push(Key(key));
                remaining = &remaining[token.len()..];
            } else {
                let c = remaining
                    .chars()
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("empty sequence"))?;
                // Dropping the Shift that an uppercase letter suggests would match another chord.
                anyhow::ensure!(
                    !c.is_ascii_uppercase(),
                    "Failed to parse chord sequence: {}",
                    sequence
                );
                keys.push(Key::from_str(&c.to_string()).map_err(|_| {
                    anyhow::anyhow!("Failed to parse chord sequence: {}", sequence)
                })?);
                remaining = &remaining[c.len_utf8()..];
            }
        }

        Ok(keys)
    }
}

#[cfg(test)]
mod sequence_tests {
    use super::*;

    #[test]
    fn arrow_escapes_round_trip_and_combine_with_ordinary_keys() {
        let sequence = r"a\up\left\down\rightb";
        let keys = Key::parse_sequence(sequence).unwrap();
        assert_eq!(
            keys,
            [
                Key(KeyA),
                Key(ArrowUp),
                Key(ArrowLeft),
                Key(ArrowDown),
                Key(ArrowRight),
                Key(KeyB),
            ]
        );
        assert_eq!(Key::serialize_sequence(&keys).as_deref(), Some(sequence));
    }

    #[test]
    fn text_characters_round_trip_through_keys_and_shift() {
        let text = "Hello, World! {x_y} \"q\" 'a\\b'\n\t`~0)";
        for character in text.chars() {
            let (key, shift) = Key::for_text_char(character).unwrap();
            assert_eq!(key.text_char(shift), Some(character), "{character:?}");
        }
        assert_eq!(Key::for_text_char('A'), Some((Key(KeyA), true)));
        assert_eq!(Key::for_text_char(' '), Some((Key(Space), false)));
        assert_eq!(Key::for_text_char('é'), None);
    }

    #[test]
    fn enter_has_newline_notation_like_any_other_special_key() {
        let keys = Key::parse_sequence(r"ab\ncd").unwrap();
        assert_eq!(
            keys,
            [Key(KeyA), Key(KeyB), Key(Enter), Key(KeyC), Key(KeyD)]
        );
        assert_eq!(Key::serialize_sequence(&keys).as_deref(), Some(r"ab\ncd"));
        assert_eq!(
            Key::parse_sequence(r"\n\up").unwrap(),
            [Key(Enter), Key(ArrowUp)]
        );
    }

    #[test]
    fn backslash_is_reserved_for_special_key_escapes() {
        for sequence in [r"\", r"a\", r"\u", r"\s", r"\unknown", r"a\\up", r"a\up\q"] {
            let error = Key::parse_sequence(sequence).unwrap_err();
            assert!(
                error.to_string().contains("invalid special-key escape"),
                "{error}"
            );
        }
        // Backslash remains available as a physical key in shortcuts and the input buffer.
        assert_eq!(Key::from_str("backslash").unwrap(), Key(Backslash));
        assert_eq!(
            Key::serialize_sequence(&[Key(Backslash)]).as_deref(),
            Some(r"\")
        );
    }

    #[test]
    fn an_uppercase_letter_names_a_shortcut_key_but_is_no_sequence_key() {
        assert_eq!(Key::from_str("A").unwrap(), Key(KeyA));
        assert!(Key::parse_sequence("aB").is_err());
    }

    #[test]
    fn command_or_control_is_the_main_modifier_of_the_platform() {
        let modifier = if cfg!(target_os = "macos") {
            MetaLeft
        } else {
            ControlLeft
        };
        for name in ["cmdorctrl", "commandorcontrol"] {
            assert_eq!(Key::from_str(name).unwrap(), Key(modifier), "{name}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_shortcut_keys_that_rdev_cannot_name_are_sent_by_key_code() {
        for (name, code) in [
            ("home", 0x73),
            ("end", 0x77),
            ("pageup", 0x74),
            ("pagedown", 0x79),
            ("delete", 0x75),
            ("insert", 0x72),
            ("num0", 0x52),
            ("numdec", 0x41),
            ("NumpadEqual", 0x51),
            ("NumpadEnter", 0x4C),
            ("f17", 0x40),
        ] {
            let key = Key::from_str(name).unwrap();
            assert_eq!(
                rdev::Key::try_from(key).unwrap(),
                rdev::Key::Unknown(code),
                "{name}"
            );
        }
        // An unnamed modifier would not reach the keys pressed after it.
        assert_eq!(
            rdev::Key::try_from(Key(MetaLeft)).unwrap(),
            rdev::Key::MetaLeft
        );
    }
}

impl FromStr for Key {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let Some(first_char) = value.chars().next() else {
            return Err(anyhow::anyhow!("Invalid key: empty string"));
        };

        if first_char.is_ascii_uppercase() && value.len() > 1 {
            KeyMappingCode::from_str(value)
                .map(Key)
                .map_err(|_| anyhow::anyhow!("Invalid key mapping id: {}", value))
        } else {
            // Lowercase means we use an abbreviated form
            // https://github.com/electron/electron/blob/26a3a8679a063623cf7e6bc1f5e07042fa953d7a/shell/common/keyboard_util.cc#L29
            let code = match value {
                "alt" | "opt" | "option" => AltLeft,
                "altgr" => AltRight,
                "backspace" => Backspace,
                "capslock" => CapsLock,
                "cmd" | "command" | "meta" | "super" => MetaLeft,
                "cmdorctrl" | "commandorcontrol" if cfg!(target_os = "macos") => MetaLeft,
                "cmdorctrl" | "commandorcontrol" => ControlLeft,
                "control" | "ctrl" => ControlLeft,
                "delete" => Delete,
                "down" => ArrowDown,
                "end" => End,
                "enter" | "return" => Enter,
                "esc" | "escape" => Escape,
                "fn" | "function" => Fn,
                "f1" => F1,
                "f2" => F2,
                "f3" => F3,
                "f4" => F4,
                "f5" => F5,
                "f6" => F6,
                "f7" => F7,
                "f8" => F8,
                "f9" => F9,
                "f10" => F10,
                "f11" => F11,
                "f12" => F12,
                "f13" => F13,
                "f14" => F14,
                "f15" => F15,
                "f16" => F16,
                "f17" => F17,
                "f18" => F18,
                "f19" => F19,
                "f20" => F20,
                "f21" => F21,
                "f22" => F22,
                "f23" => F23,
                "f24" => F24,
                "home" => Home,
                "insert" => Insert,
                "left" => ArrowLeft,
                "medianexttrack" => MediaTrackNext,
                "mediaplaypause" => MediaPlayPause,
                "mediaprevioustrack" => MediaTrackPrevious,
                "mediastop" => MediaStop,
                "num0" => Numpad0,
                "num1" => Numpad1,
                "num2" => Numpad2,
                "num3" => Numpad3,
                "num4" => Numpad4,
                "num5" => Numpad5,
                "num6" => Numpad6,
                "num7" => Numpad7,
                "num8" => Numpad8,
                "num9" => Numpad9,
                "numadd" => NumpadAdd,
                "numdec" => NumpadDecimal,
                "numdiv" => NumpadDivide,
                "numlock" => NumLock,
                "nummult" => NumpadMultiply,
                "numsub" => NumpadSubtract,
                "pagedown" | "pgdown" => PageDown,
                "pageup" | "pgup" => PageUp,
                "plus" => Equal, // plus(+) is usually shift+'=' on en-US layout
                "printscreen" => PrintScreen,
                "right" => ArrowRight,
                "scrolllock" => ScrollLock,
                "shift" => ShiftLeft,
                "space" => Space,
                "tab" => Tab,
                "up" => ArrowUp,
                "volumedown" => AudioVolumeDown,
                "volumemute" => AudioVolumeMute,
                "volumeup" => AudioVolumeUp,
                "-" | "minus" => Minus,
                "=" | "equal" | "equals" => Equal,
                "[" => BracketLeft,
                "]" => BracketRight,
                "\\" | "backslash" => Backslash,
                ";" | "semicolon" => Semicolon,
                "'" | "quote" => Quote,
                "," | "comma" => Comma,
                "." | "period" => Period,
                "/" | "slash" => Slash,
                "`" | "backtick" => Backquote,
                _ => match Key::for_text_char(first_char) {
                    Some((key, _)) if value.len() == 1 && first_char.is_ascii_alphanumeric() => {
                        key.0
                    }
                    _ => return Err(anyhow::anyhow!("Unknown key: {}", value)),
                },
            };

            Ok(Key(code))
        }
    }
}

#[cfg(target_os = "macos")]
impl TryFrom<Key> for mac_keycode::Key {
    type Error = anyhow::Error;

    fn try_from(key: Key) -> Result<Self> {
        use mac_keycode::Key as K;

        let mac_key = match key.0 {
            KeyA => K::A,
            KeyS => K::S,
            KeyD => K::D,
            KeyF => K::F,
            KeyH => K::H,
            KeyG => K::G,
            KeyZ => K::Z,
            KeyX => K::X,
            KeyC => K::C,
            KeyV => K::V,
            IntlBackslash => K::ISOSection,
            KeyB => K::B,
            KeyQ => K::Q,
            KeyW => K::W,
            KeyE => K::E,
            KeyR => K::R,
            KeyY => K::Y,
            KeyT => K::T,
            Digit1 => K::Digit1,
            Digit2 => K::Digit2,
            Digit3 => K::Digit3,
            Digit4 => K::Digit4,
            Digit6 => K::Digit6,
            Digit5 => K::Digit5,
            Equal => K::Equal,
            Digit9 => K::Digit9,
            Digit7 => K::Digit7,
            Minus => K::Minus,
            Digit8 => K::Digit8,
            Digit0 => K::Digit0,
            BracketRight => K::RightBracket,
            KeyO => K::O,
            KeyU => K::U,
            BracketLeft => K::LeftBracket,
            KeyI => K::I,
            KeyP => K::P,
            Enter => K::Return,
            KeyL => K::L,
            KeyJ => K::J,
            Quote => K::Quote,
            KeyK => K::K,
            Semicolon => K::Semicolon,
            Backslash => K::Backslash,
            Comma => K::Comma,
            Slash => K::Slash,
            KeyN => K::N,
            KeyM => K::M,
            Period => K::Period,
            Tab => K::Tab,
            Space => K::Space,
            Backquote => K::Grave,
            Backspace => K::Delete,
            Escape => K::Escape,
            MetaRight => K::RightCommand,
            MetaLeft => K::Command,
            ShiftLeft => K::Shift,
            CapsLock => K::CapsLock,
            AltLeft => K::Option,
            ControlLeft => K::Control,
            ShiftRight => K::RightShift,
            AltRight => K::RightOption,
            ControlRight => K::RightControl,
            Fn => K::Function,
            F17 => K::F17,
            NumpadDecimal => K::KeypadDecimal,
            NumpadMultiply => K::KeypadMultiply,
            NumpadAdd => K::KeypadPlus,
            AudioVolumeUp => K::VolumeUp,
            AudioVolumeDown => K::VolumeDown,
            AudioVolumeMute => K::Mute,
            NumpadDivide => K::KeypadDivide,
            NumpadEnter => K::KeypadEnter,
            NumpadSubtract => K::KeypadMinus,
            F18 => K::F18,
            F19 => K::F19,
            NumpadEqual => K::KeypadEquals,
            Numpad0 => K::Keypad0,
            Numpad1 => K::Keypad1,
            Numpad2 => K::Keypad2,
            Numpad3 => K::Keypad3,
            Numpad4 => K::Keypad4,
            Numpad5 => K::Keypad5,
            Numpad6 => K::Keypad6,
            Numpad7 => K::Keypad7,
            F20 => K::F20,
            Numpad8 => K::Keypad8,
            Numpad9 => K::Keypad9,
            F5 => K::F5,
            F6 => K::F6,
            F7 => K::F7,
            F3 => K::F3,
            F8 => K::F8,
            F9 => K::F9,
            F11 => K::F11,
            F13 => K::F13,
            F16 => K::F16,
            F14 => K::F14,
            F10 => K::F10,
            F12 => K::F12,
            F15 => K::F15,
            Insert => K::Help,
            Home => K::Home,
            PageUp => K::PageUp,
            Delete => K::ForwardDelete,
            F4 => K::F4,
            End => K::End,
            F2 => K::F2,
            PageDown => K::PageDown,
            F1 => K::F1,
            ArrowLeft => K::LeftArrow,
            ArrowRight => K::RightArrow,
            ArrowDown => K::DownArrow,
            ArrowUp => K::UpArrow,
            _ => return Err(anyhow::anyhow!("Unknown key: {:?}", key)),
        };

        Ok(mac_key)
    }
}

#[cfg(target_os = "macos")]
impl TryFrom<mac_keycode::Key> for Key {
    type Error = anyhow::Error;

    fn try_from(key: mac_keycode::Key) -> Result<Self> {
        use mac_keycode::Key as K;

        Ok(Key(match key {
            K::A => KeyA,
            K::S => KeyS,
            K::D => KeyD,
            K::F => KeyF,
            K::H => KeyH,
            K::G => KeyG,
            K::Z => KeyZ,
            K::X => KeyX,
            K::C => KeyC,
            K::V => KeyV,
            K::ISOSection => IntlBackslash,
            K::B => KeyB,
            K::Q => KeyQ,
            K::W => KeyW,
            K::E => KeyE,
            K::R => KeyR,
            K::Y => KeyY,
            K::T => KeyT,

            K::Digit1 => Digit1,
            K::Digit2 => Digit2,
            K::Digit3 => Digit3,
            K::Digit4 => Digit4,
            K::Digit5 => Digit5,
            K::Digit6 => Digit6,
            K::Digit7 => Digit7,
            K::Digit8 => Digit8,
            K::Digit9 => Digit9,
            K::Digit0 => Digit0,

            K::Equal => Equal,
            K::Minus => Minus,

            K::LeftBracket => BracketLeft,
            K::RightBracket => BracketRight,

            K::O => KeyO,
            K::U => KeyU,
            K::I => KeyI,
            K::P => KeyP,

            K::Return => Enter,
            K::L => KeyL,
            K::J => KeyJ,
            K::Quote => Quote,
            K::K => KeyK,
            K::Semicolon => Semicolon,
            K::Backslash => Backslash,

            K::Comma => Comma,
            K::Slash => Slash,
            K::N => KeyN,
            K::M => KeyM,
            K::Period => Period,

            K::Tab => Tab,
            K::Space => Space,
            K::Grave => Backquote,
            K::Delete => Backspace,
            K::Escape => Escape,

            K::Command => MetaLeft,
            K::RightCommand => MetaRight,
            K::Shift => ShiftLeft,
            K::RightShift => ShiftRight,
            K::Option => AltLeft,
            K::RightOption => AltRight,
            K::Control => ControlLeft,
            K::RightControl => ControlRight,

            K::Function => Fn,

            K::F1 => F1,
            K::F2 => F2,
            K::F3 => F3,
            K::F4 => F4,
            K::F5 => F5,
            K::F6 => F6,
            K::F7 => F7,
            K::F8 => F8,
            K::F9 => F9,
            K::F10 => F10,
            K::F11 => F11,
            K::F12 => F12,
            K::F13 => F13,
            K::F14 => F14,
            K::F15 => F15,
            K::F16 => F16,
            K::F17 => F17,
            K::F18 => F18,
            K::F19 => F19,
            K::F20 => F20,

            K::Keypad0 => Numpad0,
            K::Keypad1 => Numpad1,
            K::Keypad2 => Numpad2,
            K::Keypad3 => Numpad3,
            K::Keypad4 => Numpad4,
            K::Keypad5 => Numpad5,
            K::Keypad6 => Numpad6,
            K::Keypad7 => Numpad7,
            K::Keypad8 => Numpad8,
            K::Keypad9 => Numpad9,

            K::KeypadDecimal => NumpadDecimal,
            K::KeypadMultiply => NumpadMultiply,
            K::KeypadPlus => NumpadAdd,
            K::KeypadDivide => NumpadDivide,
            K::KeypadEnter => NumpadEnter,
            K::KeypadMinus => NumpadSubtract,
            K::KeypadEquals => NumpadEqual,

            K::VolumeUp => AudioVolumeUp,
            K::VolumeDown => AudioVolumeDown,
            K::Mute => AudioVolumeMute,

            K::Help => Insert,
            K::Home => Home,
            K::PageUp => PageUp,
            K::ForwardDelete => Delete,
            K::End => End,
            K::PageDown => PageDown,

            K::LeftArrow => ArrowLeft,
            K::RightArrow => ArrowRight,
            K::DownArrow => ArrowDown,
            K::UpArrow => ArrowUp,
            K::CapsLock => CapsLock,
            _ => return Err(anyhow::anyhow!("Unknown key: {:?}", key)),
        }))
    }
}

#[cfg(target_os = "macos")]
impl TryFrom<Key> for rdev::Key {
    type Error = anyhow::Error;

    fn try_from(key: Key) -> Result<Self, Self::Error> {
        use rdev::Key as K;
        // rdev tracks modifiers by name. It has no macOS code for many other keys, such as
        // Home, forward Delete and the keypad, so those go by key code.
        Ok(match key.0 {
            ShiftLeft => K::ShiftLeft,
            ShiftRight => K::ShiftRight,
            ControlLeft => K::ControlLeft,
            ControlRight => K::ControlRight,
            AltLeft => K::Alt,
            AltRight => K::AltGr,
            MetaLeft => K::MetaLeft,
            MetaRight => K::MetaRight,
            _ => K::Unknown(mac_keycode::Key::try_from(key)? as u32),
        })
    }
}
