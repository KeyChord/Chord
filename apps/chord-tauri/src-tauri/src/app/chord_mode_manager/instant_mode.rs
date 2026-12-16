use crate::models::{ChordKeyboardEvent, InstantModeModifier, Key, KeyEvent};
use crate::state::ChordInputState;

#[derive(Debug, PartialEq)]
pub(super) enum InstantInput {
    Pass,
    Changed,
    Execute {
        input: Vec<Key>,
        quotes: Vec<String>,
        hold: bool,
    },
}

/// Where the chord stands for Instant Mode (see `InstantModeModifier`).
#[derive(Clone, Copy, Debug)]
pub(super) struct InstantSession {
    pub modifier: InstantModeModifier,
    /// The Instant Mode key that took over from Push, if one has.
    pub push: Option<Key>,
    /// It was lifted with Push held earlier: pressing it again locks the whole input.
    pub relock: bool,
    /// Push, held only to buffer keys once the Instant Mode key has taken over.
    pub run_key: Key,
    /// Push is held, after this event.
    pub buffering: bool,
}

/// Instant Mode input. Once the Instant Mode key has taken over from Push, each key
/// pressed runs at once, after the locked keys if there are any; with Push held keys
/// buffer instead, and run when Push comes up. On its own only the first key locks,
/// and only a global one: a symbol, or a digit other than `0`. Lifting the Instant Mode
/// key with Push held and pressing it again locks everything typed (`-r` then `=` and
/// `-` run `-r=` and `-r-`). `held` is what the chord sees held after this event, the
/// activation keys left out.
pub(super) fn handle_instant_key_event(
    state: &mut ChordInputState,
    key_event: &KeyEvent,
    event: &ChordKeyboardEvent,
    held: &[Key],
    session: InstantSession,
) -> InstantInput {
    use keycode::KeyMappingCode::*;
    let Some(push) = session.push else {
        // Lifted with Push held: buffering until it is pressed again.
        if session.relock {
            state.instant_mode = Some(false);
        }
        return InstantInput::Pass;
    };
    state.instant_mode = Some(!session.buffering);
    match key_event {
        // The Instant Mode key took over from Push just now: what was typed keeps its
        // first key locked, if that is global, and the rest stays buffered while Push
        // is held.
        KeyEvent::Press(key) if *key == push && !event.repeat => {
            if session.relock {
                lock_all(state);
            } else {
                lock_first_key(state);
            }
            InstantInput::Changed
        }
        // Push comes up: the keys buffered while it was held run, and the lock stays.
        KeyEvent::Release(key) if *key == session.run_key => {
            if state.has_loose_keys() && state.selected_input_event.is_none() {
                return InstantInput::Execute {
                    input: state.input.clone(),
                    quotes: state.quotes.clone(),
                    hold: false,
                };
            }
            InstantInput::Changed
        }
        KeyEvent::Press(key) if *key == session.run_key => InstantInput::Changed,
        KeyEvent::Press(key)
            if !session.buffering
                && !event.repeat
                && !session.modifier.others_held(held)
                && !Key::modifiers().contains(key) =>
        {
            // These remain Chord's completion, cancellation and editing controls.
            if matches!(key.0, Escape | Backspace | Tab) {
                return InstantInput::Pass;
            }
            // Use sequence characters, not the modified KeyboardEvent.key ('_' on the
            // physical Minus key with Shift).
            if state.input.is_empty() && is_global_prefix(&[*key]) {
                state.input.push(*key);
                lock_first_key(state);
                return InstantInput::Changed;
            }
            if Key::serialize_sequence(&[*key]).is_none() {
                return InstantInput::Pass;
            }
            let (mut input, quotes) = state.block_input();
            input.push(*key);
            InstantInput::Execute {
                input,
                quotes,
                hold: true,
            }
        }
        _ => InstantInput::Pass,
    }
}

fn is_global_prefix(input: &[Key]) -> bool {
    input
        .first()
        .and_then(Key::to_sequence_char)
        .is_some_and(|character| {
            crate::models::is_global_first_char(character) && !matches!(character, '\'' | '`')
        })
}

/// Locks everything typed, replacing the lock and any Shift blocks.
fn lock_all(state: &mut ChordInputState) {
    state.blocks = if state.input.is_empty() {
        vec![]
    } else {
        vec![state.input.len() as u32]
    };
    state.open_block = false;
}

/// Locks the first key of the input, if nothing is locked yet and it is global.
fn lock_first_key(state: &mut ChordInputState) {
    if state.blocks.is_empty() && !state.open_block && is_global_prefix(&state.input) {
        state.blocks = vec![1];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keycode::KeyMappingCode::{self, *};
    use std::collections::HashSet;

    /// A chord after Caps Lock + Space, Space being Push, as `ChordInputManager` sees it.
    /// Keys the input manager would buffer are appended here.
    struct Input {
        state: ChordInputState,
        modifier: InstantModeModifier,
        push: Option<Key>,
        relock: bool,
        /// Physical keys held besides Leader.
        held: HashSet<Key>,
        runs: Vec<(Vec<Key>, bool)>,
    }

    impl Input {
        /// Caps Lock + Space with `buffer` typed, Right Command the Instant Mode key.
        fn new(buffer: &str) -> Self {
            Self {
                state: ChordInputState {
                    input: keys(buffer),
                    ..Default::default()
                },
                modifier: InstantModeModifier::MetaRight,
                push: None,
                relock: false,
                held: HashSet::from([Key(Space)]),
                runs: vec![],
            }
        }

        /// Caps Lock + Right Command.
        fn instant() -> Self {
            let mut input = Self::new("");
            input.held = HashSet::from([Key(MetaRight)]);
            input.push = Some(Key(MetaRight));
            input.state.instant_mode = Some(true);
            input
        }

        fn event(&mut self, event: KeyEvent) -> InstantInput {
            let repeat = match event {
                KeyEvent::Press(key) => !self.held.insert(key),
                KeyEvent::Release(key) => {
                    self.held.remove(&key);
                    if self.push == Some(key) && self.held.contains(&Key(Space)) {
                        self.push = None;
                        self.relock = true;
                    }
                    false
                }
            };
            // The keyboard lets the Instant Mode key take over while Space holds a chord.
            if let KeyEvent::Press(key) = event {
                if !repeat
                    && self.push.is_none()
                    && self.modifier.is_key(&key)
                    && self.held.contains(&Key(Space))
                {
                    self.push = Some(key);
                }
            }
            let chord_keys: Vec<Key> = self
                .held
                .iter()
                .copied()
                .filter(|key| *key != Key(Space) && Some(*key) != self.push)
                .collect();
            let keyboard = ChordKeyboardEvent::new(&event, &chord_keys, repeat);
            let session = InstantSession {
                modifier: self.modifier,
                push: self.push,
                relock: self.relock,
                run_key: Key(Space),
                buffering: self.push.is_some() && self.held.contains(&Key(Space)),
            };
            let result =
                handle_instant_key_event(&mut self.state, &event, &keyboard, &chord_keys, session);
            match &result {
                InstantInput::Execute { input, hold, .. } => {
                    self.runs.push((input.clone(), *hold));
                    // What `ChordInputManager::set_executed_event` keeps.
                    self.state.input = self.state.block_input().0;
                }
                InstantInput::Pass => {
                    // Buffered as usual.
                    if let KeyEvent::Press(key) = event {
                        if !repeat && Key::serialize_sequence(&[key]).is_some() {
                            self.state.input.push(key);
                        }
                    }
                }
                InstantInput::Changed => {}
            }
            result
        }

        fn press(&mut self, key: KeyMappingCode) -> InstantInput {
            self.event(KeyEvent::Press(Key(key)))
        }

        fn release(&mut self, key: KeyMappingCode) -> InstantInput {
            self.event(KeyEvent::Release(Key(key)))
        }

        fn tap(&mut self, key: KeyMappingCode) -> InstantInput {
            let result = self.press(key);
            self.release(key);
            result
        }

        fn runs(&self) -> Vec<(String, bool)> {
            self.runs
                .iter()
                .map(|(input, hold)| (Key::serialize_sequence(input).unwrap(), *hold))
                .collect()
        }

        fn locked(&self, prefix: &str) {
            assert_eq!(self.state.block_len(), keys(prefix).len());
            assert_eq!(self.state.input[..self.state.block_len()], keys(prefix));
        }
    }

    fn keys(input: &str) -> Vec<Key> {
        Key::parse_sequence(input).unwrap()
    }

    fn held(input: &str) -> (String, bool) {
        (input.into(), true)
    }

    fn released(input: &str) -> (String, bool) {
        (input.into(), false)
    }

    #[test]
    fn outside_instant_mode_nothing_changes() {
        let mut input = Input::new("-");
        for key in [MetaLeft, ShiftLeft, KeyA] {
            assert_eq!(input.press(key), InstantInput::Pass);
        }
        assert_eq!(input.state.instant_mode, None);
        assert!(input.runs.is_empty());
    }

    #[test]
    fn each_key_runs_alone_while_the_instant_mode_key_is_held() {
        let mut input = Input::instant();
        for key in [KeyA, KeyA, KeyW, ArrowLeft] {
            assert!(matches!(input.press(key), InstantInput::Execute { .. }));
            assert_eq!(input.press(key), InstantInput::Pass, "autorepeat");
            input.release(key);
        }
        assert_eq!(
            input.runs(),
            [held("a"), held("a"), held("w"), held(r"\left")]
        );
        assert!(input.state.input.is_empty());
    }

    #[test]
    fn a_global_first_key_locks_alone_and_the_keys_after_it_run_with_it() {
        for first in [Minus, Slash, Semicolon, Digit1] {
            let mut input = Input::instant();
            assert_eq!(input.tap(first), InstantInput::Changed);
            input.locked(&Key::serialize_sequence(&[Key(first)]).unwrap());
            input.tap(KeyW);
            // Only the first key locks: a second symbol runs too.
            input.tap(Minus);
            let first = Key::serialize_sequence(&[Key(first)]).unwrap();
            assert_eq!(
                input.runs(),
                [held(&format!("{first}w")), held(&format!("{first}-"))]
            );
        }
        // Letters, `0`, and quotes do not lock.
        for first in [KeyG, Digit0] {
            let mut input = Input::instant();
            assert!(matches!(input.tap(first), InstantInput::Execute { .. }));
            assert!(input.state.blocks.is_empty());
        }
        let mut input = Input::instant();
        assert!(matches!(input.tap(Quote), InstantInput::Execute { .. }));
    }

    #[test]
    fn holding_space_buffers_keys_that_run_together_when_it_comes_up() {
        let mut input = Input::instant();
        input.tap(Minus);
        assert_eq!(input.press(Space), InstantInput::Changed);
        assert_eq!(input.state.instant_mode, Some(false));
        input.tap(KeyW);
        input.tap(KeyM);
        assert!(input.runs.is_empty());
        assert!(matches!(input.release(Space), InstantInput::Execute { .. }));
        assert_eq!(input.state.instant_mode, Some(true));
        // The lock stays for the keys after.
        input.locked("-");
        input.tap(KeyA);
        assert_eq!(input.runs(), [released("-wm"), held("-a")]);
        // Space with nothing typed runs nothing.
        input.press(Space);
        assert_eq!(input.release(Space), InstantInput::Changed);
        assert_eq!(input.runs.len(), 2);
    }

    #[test]
    fn the_key_taking_over_during_a_chord_locks_only_the_first_key_and_space_buffers() {
        let mut input = Input::new("-w");
        assert_eq!(input.press(MetaRight), InstantInput::Changed);
        assert_eq!(input.state.instant_mode, Some(false));
        input.locked("-");
        // Space is still held: keys go on buffering.
        input.tap(KeyM);
        assert!(input.runs.is_empty());
        assert!(matches!(input.release(Space), InstantInput::Execute { .. }));
        input.tap(KeyA);
        assert_eq!(input.runs(), [released("-wm"), held("-a")]);

        // A letter-led buffer locks nothing and runs as typed.
        let mut input = Input::new("gd");
        input.press(MetaRight);
        assert!(input.state.blocks.is_empty());
        input.release(Space);
        input.tap(KeyA);
        assert_eq!(input.runs(), [released("gd"), held("a")]);
    }

    #[test]
    fn lifting_and_pressing_the_key_again_with_space_held_locks_everything_typed() {
        let mut input = Input::instant();
        input.tap(Minus);
        input.press(Space);
        input.tap(KeyR);
        // Lifting Command with Space down buffers, as in a Caps Lock + Space chord.
        assert_eq!(input.release(MetaRight), InstantInput::Pass);
        assert_eq!(input.state.instant_mode, Some(false));
        input.tap(KeyX);
        input.press(Backspace);
        input.state.input.pop();
        input.release(Backspace);
        assert_eq!(input.press(MetaRight), InstantInput::Changed);
        input.locked("-r");
        assert_eq!(input.release(Space), InstantInput::Changed);
        assert_eq!(input.state.instant_mode, Some(true));
        input.tap(Equal);
        input.tap(Minus);
        input.tap(Equal);
        assert_eq!(input.runs(), [held("-r="), held("-r-"), held("-r=")]);

        // Again, to lock something else.
        input.press(Space);
        input.release(MetaRight);
        input.state.input = keys("-m");
        input.press(MetaRight);
        input.locked("-m");
    }

    #[test]
    fn controls_and_other_modifiers_keep_their_behavior() {
        let mut input = Input::instant();
        input.tap(Minus);
        for key in [Escape, Backspace, Tab] {
            assert_eq!(input.press(key), InstantInput::Pass);
            input.release(key);
        }
        input.state.input = keys("-");
        // Left Command, or Shift, with the key is another combination.
        for modifier in [MetaLeft, ShiftLeft, ControlLeft] {
            input.press(modifier);
            assert_eq!(input.press(KeyA), InstantInput::Pass);
            input.release(KeyA);
            input.release(modifier);
        }
        assert!(input.runs.is_empty());
    }
}
