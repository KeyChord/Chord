use crate::models::{ActivationKeys, ChordKeyboardEvent, InstantModeModifier, Key, KeyEvent};
use keycode::KeyMappingCode::{Backspace, Escape, ShiftLeft, ShiftRight};
use std::collections::HashSet;

/// Physical keys are tracked in capture order. The activation keys belong to the
/// gesture, so only the remaining modifiers affect normal chord input.
#[derive(Default)]
pub(super) struct SessionKeys {
    pub activation: ActivationKeys,
    pub instant_modifier: InstantModeModifier,
    /// The Instant Mode key that took over from Push: with Leader it started the chord,
    /// or it was pressed during it (see `InstantModeModifier`). The chord ends when it
    /// comes up, and Push only buffers keys while it is held.
    instant: Option<Key>,
    /// The Instant Mode key was lifted with Push held, giving the chord back to Push:
    /// pressing it again locks the whole input (see `InstantModeModifier`).
    relock: bool,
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
        instant: Option<Key>,
    ) -> Self {
        let mut session = Self {
            activation,
            instant_modifier,
            instant,
            ..Default::default()
        };
        session.resume(held_modifiers);
        session
    }

    /// Both the activating press and the press closing a quote are consumed by
    /// the controller. Seed their held state before the first repeat arrives.
    pub fn resume(&mut self, held_modifiers: &[Key]) {
        self.held.retain(|key| !Key::MODIFIERS.contains(key));
        self.held.extend(held_modifiers);
        self.held.insert(self.activation.leader);
        self.held.insert(self.push());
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

    /// Leader, Push, and the Instant Mode key once it has taken over from Push.
    pub fn is_activation_key(&self, key: &Key) -> bool {
        *key == self.activation.leader || *key == self.activation.push || Some(*key) == self.instant
    }

    /// The key whose release ends the chord: Push, or the Instant Mode key once it has
    /// taken over.
    pub fn push(&self) -> Key {
        self.instant.unwrap_or(self.activation.push)
    }

    /// The Instant Mode key has taken over from Push.
    pub fn is_instant(&self) -> bool {
        self.instant.is_some()
    }

    /// `key`, the Instant Mode key, takes over from Push.
    pub fn take_push(&mut self, key: Key) {
        self.instant = Some(key);
    }

    /// `key` comes up. When it is the Instant Mode key and Push is held, the chord goes
    /// back to Push, which ends it when it comes up.
    pub fn release_push(&mut self, key: Key) {
        if self.instant == Some(key) && self.held.contains(&self.activation.push) {
            self.instant = None;
            self.relock = true;
        }
    }

    /// The Instant Mode key gave the chord back to Push earlier: pressing it again
    /// locks the whole input.
    pub fn relocks(&self) -> bool {
        self.relock
    }

    /// In Instant Mode, Push is held: keys are buffered, to run when it comes up.
    pub fn buffering(&self) -> bool {
        self.instant.is_some() && self.held.contains(&self.activation.push)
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
            KeyEvent::Release(key) if *key == self.activation.leader => None,
            KeyEvent::Release(_) => return QuoteChange::Unchanged,
            KeyEvent::Press(key) => {
                let Some(edit) = self.quote_edit(key, caps_lock) else {
                    return QuoteChange::Unchanged;
                };
                if self.activation.leader == *key {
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
        let is_shift = |key: &Key| matches!(key.0, ShiftLeft | ShiftRight);
        if Key::MODIFIERS.contains(key)
            || modifiers
                .clone()
                .any(|held| Key::MODIFIERS.contains(held) && !is_shift(held))
        {
            return None;
        }
        if key.0 == Backspace {
            return Some(QuoteEdit::Backspace);
        }
        let shift = modifiers.any(is_shift);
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
            None,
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
            None,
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
            leader: Key(ControlRight),
            push: Key(ShiftLeft),
        };
        let mut session = SessionKeys::new(
            activation,
            &[Key(ControlRight), Key(ShiftLeft)],
            InstantModeModifier::Shift,
            None,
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
                    leader: Key(leader),
                    push: Key(Tab),
                },
                &[],
                InstantModeModifier::Meta,
                None,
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
                leader: Key(Escape),
                push: Key(F6),
            },
            &[],
            InstantModeModifier::Meta,
            None,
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
