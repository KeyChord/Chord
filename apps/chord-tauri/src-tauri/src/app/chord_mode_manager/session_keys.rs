use crate::models::{ActivationKeys, ChordKeyboardEvent, InstantModeModifier, Key, KeyEvent};
use keycode::KeyMappingCode::{Backspace, Escape, ShiftLeft, ShiftRight};
use std::collections::HashSet;

/// Physical keys are tracked in capture order. The activation keys belong to the
/// gesture, so only the remaining modifiers affect normal chord input.
#[derive(Default)]
pub(super) struct SessionKeys {
    pub activation: ActivationKeys,
    pub instant_modifier: InstantModeModifier,
    /// The chord was started with the Instant Mode key and Push (see
    /// `InstantActivation`): it lasts while that key is held, not Push.
    pub instant_session: bool,
    held: HashSet<Key>,
    carried: HashSet<Key>,
    pending_leader: Vec<QuoteEdit>,
}

enum QuoteEdit {
    Type(char),
    Backspace,
    Cancel,
}

#[derive(PartialEq, Debug)]
pub(super) enum QuoteChange {
    Unchanged,
    Edited,
    Cancelled,
}

impl SessionKeys {
    pub fn new(
        activation: ActivationKeys,
        held_modifiers: &[Key],
        instant_modifier: InstantModeModifier,
        instant_session: bool,
    ) -> Self {
        let mut session = Self {
            activation,
            instant_modifier,
            instant_session,
            ..Default::default()
        };
        session.resume(held_modifiers);
        session
    }

    /// Both the activating press and the press closing a quote are consumed by
    /// the controller. Seed their held state before the first repeat arrives.
    pub fn resume(&mut self, held_modifiers: &[Key]) {
        let modifiers = Key::modifiers();
        self.held.retain(|key| !modifiers.contains(key));
        self.held.extend(held_modifiers);
        // An Instant Mode chord starts without Leader.
        if !self.instant_session {
            self.held.extend(self.activation.leader);
        }
        self.held.insert(self.activation.push);
        self.pending_leader.clear();
        self.carried.clear();
    }

    /// Takes the modifiers as the physical keyboard holds them, `held`, before `event`
    /// is tracked. The physical keyboard has the last word on what is down (see
    /// `PhysicalKeyboard::release_unseen_modifiers`); a session that kept its own count
    /// could go on reading every key as a shortcut after a lost release. `event`'s own
    /// key is left for `track`, which tells a repeat from a fresh press.
    pub fn follow_modifiers(&mut self, held: &[Key], event: &KeyEvent) {
        let (KeyEvent::Press(own) | KeyEvent::Release(own)) = event;
        for key in Key::MODIFIERS {
            if key == *own {
                continue;
            }
            if held.contains(&key) {
                self.held.insert(key);
            } else if self.held.remove(&key) {
                self.carried.remove(&key);
            }
        }
    }

    pub fn is_activation_key(&self, key: &Key) -> bool {
        Some(*key) == self.activation.leader || *key == self.activation.push
    }

    pub fn chord_keys(&self) -> impl Iterator<Item = &Key> {
        self.held.iter().filter(|key| !self.is_activation_key(key))
    }

    fn track(&mut self, event: &KeyEvent) -> bool {
        match event {
            KeyEvent::Press(key) => self.held.insert(*key),
            KeyEvent::Release(key) => {
                self.held.remove(key);
                self.carried.remove(key);
                true
            }
        }
    }

    pub fn chord_event(&mut self, event: &KeyEvent) -> ChordKeyboardEvent {
        let fresh = self.track(event);
        ChordKeyboardEvent::new(
            event,
            &self.chord_keys().copied().collect::<Vec<_>>(),
            !fresh,
        )
    }

    pub fn open_quote(&mut self) {
        self.carried.clone_from(&self.held);
        self.pending_leader.clear();
    }

    /// A printable Leader can type into a quote, and Escape can be a Leader.
    /// Defer its edits until it is released or another character is typed. If
    /// Push closes the quote first, resume() discards the activation keystrokes.
    pub fn type_into_quote(
        &mut self,
        text: &mut String,
        event: &KeyEvent,
        caps_lock: bool,
    ) -> QuoteChange {
        self.track(event);
        let edit = match event {
            KeyEvent::Release(key) if Some(*key) == self.activation.leader => None,
            KeyEvent::Release(_) => return QuoteChange::Unchanged,
            KeyEvent::Press(key) => {
                let Some(edit) = self.quote_edit(key, caps_lock) else {
                    return QuoteChange::Unchanged;
                };
                if self.activation.leader == Some(*key) {
                    self.pending_leader.push(edit);
                    return QuoteChange::Unchanged;
                }
                Some(edit)
            }
        };
        let mut changed = QuoteChange::Unchanged;
        for edit in self.pending_leader.drain(..).chain(edit) {
            match edit {
                QuoteEdit::Type(character) => text.push(character),
                QuoteEdit::Backspace => {
                    if text.pop().is_none() {
                        continue;
                    }
                }
                QuoteEdit::Cancel => return QuoteChange::Cancelled,
            }
            changed = QuoteChange::Edited;
        }
        changed
    }

    fn quote_edit(&self, key: &Key, caps_lock: bool) -> Option<QuoteEdit> {
        if self.carried.contains(key) {
            return None;
        }
        if key.0 == Escape {
            return Some(QuoteEdit::Cancel);
        }
        // A modifier carried in as Push or Leader still belongs to the opening
        // gesture. After releasing it, a fresh Shift press types capitals as usual.
        let mut modifiers = self
            .held
            .iter()
            .filter(|held| !self.is_activation_key(held) || !self.carried.contains(held));
        let non_shift = Key::non_shift_modifiers();
        if Key::modifiers().contains(key) || modifiers.clone().any(|held| non_shift.contains(held))
        {
            return None;
        }
        if key.0 == Backspace {
            return Some(QuoteEdit::Backspace);
        }
        let shift = modifiers.any(|key| matches!(key.0, ShiftLeft | ShiftRight));
        key.text_char(shift || (caps_lock && key.is_letter()))
            .map(QuoteEdit::Type)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyEvent::{Press, Release};
    use keycode::KeyMappingCode::*;

    #[test]
    fn the_session_drops_a_modifier_the_keyboard_no_longer_holds() {
        // The chord began with an Fn whose release was lost on the way to Chord.
        let mut session = SessionKeys::new(
            ActivationKeys::default(),
            &[Key(Fn)],
            InstantModeModifier::Meta,
            false,
        );
        assert!(session.chord_keys().any(|key| key.0 == Fn));
        // The keyboard holds no modifier when A is pressed.
        session.follow_modifiers(&[], &Press(Key(KeyA)));
        session.chord_event(&Press(Key(KeyA)));
        assert_eq!(
            session.chord_keys().copied().collect::<Vec<_>>(),
            [Key(KeyA)]
        );
    }

    #[test]
    fn following_the_keyboard_leaves_the_events_own_key_to_tell_a_fresh_press() {
        let mut session = SessionKeys::new(
            ActivationKeys::default(),
            &[],
            InstantModeModifier::Meta,
            false,
        );
        session.follow_modifiers(&[Key(ShiftLeft)], &Press(Key(ShiftLeft)));
        assert!(!session.chord_event(&Press(Key(ShiftLeft))).repeat);
        session.follow_modifiers(&[Key(ShiftLeft)], &Press(Key(KeyG)));
        assert!(session.chord_event(&Press(Key(KeyG))).shift_key);
        // A quote ignores the keys held when it opened, until they are released.
        session.open_quote();
        session.follow_modifiers(&[], &Press(Key(KeyH)));
        let mut text = String::new();
        session.type_into_quote(&mut text, &Press(Key(KeyH)), false);
        assert_eq!(text, "h");
    }

    #[test]
    fn carried_role_modifiers_do_not_block_text_but_fresh_shift_still_capitalizes() {
        let activation = ActivationKeys {
            leader: Some(Key(ControlRight)),
            push: Key(ShiftLeft),
        };
        let mut session = SessionKeys::new(
            activation,
            &[Key(ControlRight), Key(ShiftLeft)],
            InstantModeModifier::Shift,
            false,
        );
        let mut text = String::new();
        session.open_quote();
        for event in [
            Press(Key(KeyA)),
            Release(Key(KeyA)),
            Release(Key(ControlRight)),
            Release(Key(ShiftLeft)),
            Press(Key(ShiftLeft)),
            Press(Key(KeyB)),
            Release(Key(KeyB)),
            Release(Key(ShiftLeft)),
        ] {
            session.type_into_quote(&mut text, &event, false);
        }
        assert_eq!(text, "aB");
    }

    #[test]
    fn leader_can_type_and_edit_a_quote_without_leaking_its_closing_press() {
        for (leader, before, tapped, overlapped) in
            [(KeyL, "x", "xl", "xlla"), (Backspace, "xxx", "xx", "xa")]
        {
            let mut session = SessionKeys::new(
                ActivationKeys {
                    leader: Some(Key(leader)),
                    push: Key(Tab),
                },
                &[],
                InstantModeModifier::Meta,
                false,
            );
            session.open_quote();
            let mut text = before.to_string();
            for event in [
                Release(Key(leader)),
                Release(Key(Tab)),
                Press(Key(leader)),
                Release(Key(leader)),
            ] {
                session.type_into_quote(&mut text, &event, false);
            }
            assert_eq!(text, tapped);
            // Overlapping normal keystrokes keep their order.
            for event in [
                Press(Key(leader)),
                Press(Key(KeyA)),
                Release(Key(leader)),
                Release(Key(KeyA)),
            ] {
                session.type_into_quote(&mut text, &event, false);
            }
            assert_eq!(text, overlapped);
            session.type_into_quote(&mut text, &Press(Key(leader)), false);
            session.resume(&[]);
            assert_eq!(text, overlapped);
            assert!(session.chord_event(&Press(Key(Tab))).repeat);
        }
    }

    #[test]
    fn escape_leader_can_cancel_with_a_tap_or_close_with_push() {
        let mut session = SessionKeys::new(
            ActivationKeys {
                leader: Some(Key(Escape)),
                push: Key(F6),
            },
            &[],
            InstantModeModifier::Meta,
            false,
        );
        session.open_quote();
        let mut text = String::new();
        session.type_into_quote(&mut text, &Release(Key(Escape)), false);
        assert_eq!(
            session.type_into_quote(&mut text, &Press(Key(Escape)), false),
            QuoteChange::Unchanged
        );
        assert_eq!(
            session.type_into_quote(&mut text, &Release(Key(Escape)), false),
            QuoteChange::Cancelled
        );
        session.type_into_quote(&mut text, &Press(Key(Escape)), false);
        session.resume(&[]);
        session.open_quote();
        assert_eq!(
            session.type_into_quote(&mut text, &Release(Key(Escape)), false),
            QuoteChange::Unchanged
        );
    }
}
