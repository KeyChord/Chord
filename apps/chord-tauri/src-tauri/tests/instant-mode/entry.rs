//! The real ChordInputManager::handle_key_event and buffer helpers, extracted by
//! build.rs without changes. Only app services and execution are simulated.
use crate::{
    instant_mode::{InstantInput, InstantSession, handle_instant_key_event},
    models::*,
    session_keys::{QuoteChange, SessionKeys},
    state::ChordInputState,
};
use anyhow::Result;
use keycode::KeyMappingCode;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
enum ChordEventTrigger {
    Keydown,
    Keypress,
    Keyup,
    Input,
}

#[derive(Default)]
struct Observable(Mutex<ChordInputState>);
impl Observable {
    fn get_state(&self) -> Result<ChordInputState> {
        Ok(self.0.lock().clone())
    }
    fn set_state(&self, update: impl FnOnce(ChordInputState) -> ChordInputState) -> Result<()> {
        let mut state = self.0.lock();
        *state = update(state.clone());
        Ok(())
    }
}
#[derive(Default)]
struct Sequence {
    keys: SessionKeys,
    macros: ChordMacros,
}
#[derive(Default)]
struct Handle {
    panel: Panel,
}
impl Handle {
    fn settings(&self) -> &Self {
        self
    }
    fn typing_sounds_enabled(&self) -> bool {
        false
    }
    fn app_state(&self) -> &Self {
        self
    }
    fn chord_mode_manager(&self) -> &Self {
        self
    }
}
#[derive(Default)]
struct Panel;
impl Panel {
    fn toggle(&self) -> Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct SilentSound;
impl SilentSound {
    fn prepare(&self) {}
}

#[derive(Default)]
struct ChordInputManager {
    typing_sound: SilentSound,
    active_task_run: Mutex<Option<(ChordInputEvent, ())>>,
    observable: Observable,
    sequence: Mutex<Sequence>,
    executions: AtomicU64,
    handle: Handle,
    runs: Mutex<Vec<(Vec<Key>, bool, ChordKeyboardEvent)>>,
    fail_next: AtomicBool,
}

impl ChordInputManager {
    fn play_typing_sound(&self) {}
    fn end_active_task(&self) {
        self.active_task_run.lock().take();
    }
    fn reset_matching_chords(&self) -> Result<()> {
        Ok(())
    }
    fn dispatch_current_buffer(
        &self,
        _: &[ChordEventTrigger],
        _: &ChordKeyboardEvent,
    ) -> Result<()> {
        Ok(())
    }
    fn resolve_dispatch(
        &self,
        _: &mut Sequence,
        _: &[Key],
        _: &[String],
        _: &[ChordEventTrigger],
        _: Option<&ChordKeyboardEvent>,
    ) -> Result<()> {
        Ok(())
    }
    fn run_dispatch(&self, _: (), _: RunSource) -> Result<()> {
        Ok(())
    }
    fn execute_input(
        &self,
        keys: &[Key],
        quotes: &[String],
        triggers: &[ChordEventTrigger],
        event: &ChordKeyboardEvent,
        hold: bool,
    ) -> Result<()> {
        assert!(triggers.contains(&ChordEventTrigger::Input));
        if !hold
            && event.r#type == "keydown"
            && matches!(event.code.as_str(), "ShiftLeft" | "ShiftRight")
        {
            assert!(triggers.contains(&ChordEventTrigger::Keydown));
            assert!(triggers.contains(&ChordEventTrigger::Keypress));
        }
        self.runs.lock().push((keys.to_vec(), hold, event.clone()));
        if self.fail_next.swap(false, Ordering::SeqCst) {
            return self.fail_input(keys, quotes, "No chord found".into());
        }
        let input = ChordInputEvent {
            input: keys.to_vec(),
            quotes: quotes.to_vec(),
            ..Default::default()
        };
        if hold {
            *self.active_task_run.lock() = Some((input.clone(), ()));
        }
        self.set_executed_event(input)
    }
}
include!(concat!(env!("OUT_DIR"), "/manager.rs"));

use keycode::KeyMappingCode::*;
fn new_manager() -> ChordInputManager {
    let manager = ChordInputManager::default();
    manager.begin(
        ActivationKeys::default(),
        &[],
        InstantModeModifier::MetaRight,
        None,
    );
    manager
}
fn keys(text: &str) -> Vec<Key> {
    Key::parse_sequence(text).unwrap()
}
fn press(manager: &ChordInputManager, key: KeyMappingCode) {
    manager
        .handle_key_event(&KeyEvent::Press(Key(key)))
        .unwrap();
}
fn release(manager: &ChordInputManager, key: KeyMappingCode) {
    manager
        .handle_key_event(&KeyEvent::Release(Key(key)))
        .unwrap();
}
fn tap(manager: &ChordInputManager, key: KeyMappingCode) {
    press(manager, key);
    release(manager, key);
}
fn input(manager: &ChordInputManager) -> ChordInputState {
    manager.observable.get_state().unwrap()
}
fn ran(manager: &ChordInputManager) -> Vec<String> {
    manager
        .runs
        .lock()
        .iter()
        .map(|(input, ..)| Key::serialize_sequence(input).unwrap())
        .collect()
}
fn text(manager: &ChordInputManager, text: &str) {
    for key in keys(text) {
        tap(manager, key.0);
    }
}

#[test]
fn keyboard_entry_preserves_local_blocks_meta_config_and_insert_modes() {
    let manager = new_manager();
    text(&manager, "g");
    press(&manager, ShiftLeft);
    tap(&manager, KeyD);
    release(&manager, ShiftLeft);
    assert_eq!(input(&manager).blocks, [2]);
    assert_eq!(input(&manager).instant_mode, None);
    text(&manager, "e");
    release(&manager, Space);
    assert_eq!(ran(&manager), ["gde"]);
    assert_eq!(input(&manager).input, keys("gd"));
    manager.reset().unwrap();
    press(&manager, ShiftLeft);
    tap(&manager, Quote);
    assert!(input(&manager).inserting);
    assert_eq!(input(&manager).instant_mode, None);
}

#[test]
fn shift_types_blocks_in_a_chord_when_it_is_not_the_instant_mode_key() {
    let manager = new_manager();
    // Shift after a global prefix types a block.
    tap(&manager, Minus);
    press(&manager, ShiftLeft);
    tap(&manager, KeyW);
    release(&manager, ShiftLeft);
    assert_eq!(input(&manager).blocks, [2]);
    assert_eq!(input(&manager).instant_mode, None);
    text(&manager, "a");
    release(&manager, Space);
    assert_eq!(ran(&manager), ["-wa"]);
    assert_eq!(input(&manager).input, keys("-w"));
    // Command held in an ordinary chord is a shortcut: it runs and locks nothing.
    let manager = new_manager();
    press(&manager, MetaRight);
    tap(&manager, Minus);
    tap(&manager, KeyA);
    release(&manager, MetaRight);
    assert!(ran(&manager).is_empty());
    assert_eq!(input(&manager).instant_mode, None);
    assert!(input(&manager).blocks.is_empty());
}

#[test]
fn custom_push_release_submits_and_leader_presses_execute_and_repeat() {
    // Both roles would otherwise change how the input is interpreted.
    let manager = ChordInputManager::default();
    let keys = ActivationKeys {
        leader: Key(Backspace),
        push: Key(ShiftRight),
    };
    manager.begin(keys, &[Key(ShiftRight)], InstantModeModifier::Shift, None);
    release(&manager, Backspace);
    text(&manager, "ab");
    release(&manager, Space);
    assert!(ran(&manager).is_empty());
    press(&manager, Backspace);
    press(&manager, Backspace);
    assert_eq!(ran(&manager), ["ab"]);
    assert!(manager.active_task_run.lock().is_some());
    release(&manager, Backspace);
    assert!(manager.active_task_run.lock().is_none());
    tap(&manager, Backspace);
    text(&manager, "cd");
    release(&manager, ShiftRight);
    assert_eq!(ran(&manager), ["ab", "ab", "cd"]);
    let runs = manager.runs.lock();
    assert!(runs[0].1 && !runs[0].2.shift_key);
    assert!(!runs[2].1 && runs[2].2.code == "ShiftRight");
}

#[test]
fn activation_modifiers_are_reserved_by_physical_side() {
    let manager = ChordInputManager::default();
    let keys = ActivationKeys {
        leader: Key(MetaRight),
        push: Key(ControlLeft),
    };
    manager.begin(
        keys,
        &[Key(MetaRight), Key(ControlLeft)],
        InstantModeModifier::Meta,
        None,
    );
    text(&manager, "-w");
    assert_eq!(input(&manager).instant_mode, None);
    // Leader and Push are not read as modifiers.
    tap(&manager, KeyA);
    release(&manager, ControlLeft);
    assert_eq!(ran(&manager), ["-wa"]);
    let runs = manager.runs.lock();
    assert!(!runs[0].2.meta_key && !runs[0].2.ctrl_key);
}

#[test]
fn successive_chords_can_use_an_ordinary_control_as_push() {
    let manager = ChordInputManager::default();
    for push in [Tab, Escape, Quote, KeyJ, ControlRight] {
        let activation = ActivationKeys {
            leader: Key(F5),
            push: Key(push),
        };
        manager.begin(activation, &[], InstantModeModifier::Meta, None);
        text(&manager, "a");
        press(&manager, push); // OS repeat of the activation
        press(&manager, CapsLock);
        release(&manager, CapsLock);
        release(&manager, Space);
        assert_eq!(input(&manager).input, keys("a"));
        assert!(!input(&manager).inserting);
        release(&manager, push);
        assert_eq!(
            input(&manager).selected_input_event.unwrap().input,
            keys("a")
        );
        manager.reset().unwrap();
    }
    assert_eq!(ran(&manager), ["a"; 5]);
}

#[derive(Clone, Copy, derive_more::Display, PartialEq, Debug, Default)]
enum AppMode {
    #[default]
    Idle,
    Chord,
}

#[derive(Default)]
struct Controller {
    mode: std::cell::Cell<AppMode>,
    handle: ControllerHandle,
    instant_modifier: std::cell::Cell<InstantModeModifier>,
}
#[derive(Default)]
struct ControllerHandle {
    input_manager: ChordInputManager,
}
impl ControllerHandle {
    fn app_state(&self) -> &Self {
        self
    }
    fn keyboard(&self) -> &Self {
        self
    }
    fn on_normal_mode_started(&self, _: ActivationKeys, _: Option<bool>) {}
    fn chord_mode_manager(&self) -> &Self {
        self
    }
}
impl Controller {
    fn app_mode(&self) -> AppMode {
        self.mode.get()
    }
    fn set_chord_mode(
        &self,
        activation: ActivationKeys,
        held_modifiers: &[Key],
        instant: Option<Key>,
    ) -> Result<()> {
        self.mode.set(AppMode::Chord);
        self.handle.input_manager.begin(
            activation,
            held_modifiers,
            self.instant_modifier.get(),
            instant,
        );
        Ok(())
    }
    fn set_idle_mode(&self) -> Result<()> {
        self.mode.set(AppMode::Idle);
        self.handle.input_manager.reset()
    }
    fn capture(
        &self,
        physical: &mut PhysicalKeyboard,
        event: KeyEvent,
        repeat: bool,
    ) -> KeyEventAction {
        // Caps Lock is remapped, so the tap knows its lock state.
        let caps_lock_on = (event == KeyEvent::Press(Key(CapsLock))).then_some(false);
        let (action, input) = physical.capture(event, repeat, caps_lock_on);
        if let Some(input) = input {
            self.handle_key_event(&input).unwrap();
            physical.processed(
                &input,
                self.app_mode() == AppMode::Chord,
                self.handle.input_manager.is_inserting(),
            );
        }
        action
    }

    /// What the tap does before each event: releases the modifiers its flags show up.
    fn release_unseen(
        &self,
        physical: &mut PhysicalKeyboard,
        up: crate::keyboard_state::ModifiersUp,
        event: &KeyEvent,
    ) {
        let (KeyEvent::Press(key) | KeyEvent::Release(key)) = event;
        for input in physical.release_unseen_modifiers(up, Some(*key)).inputs {
            self.handle_key_event(&input).unwrap();
            physical.processed(
                &input,
                self.app_mode() == AppMode::Chord,
                self.handle.input_manager.is_inserting(),
            );
        }
    }

    fn event(&self, event: KeyEvent, activation_keys: ActivationKeys, activates: bool) {
        self.handle_key_event(&CapturedKeyEvent {
            event,
            activation_keys,
            activates,
            instant: None,
            held_modifiers: vec![],
            caps_lock_before_leader: None,
            gesture: 1,
            may_edit_quote: false,
        })
        .unwrap();
    }
}
include!(concat!(env!("OUT_DIR"), "/controller.rs"));

#[test]
fn controller_pins_push_until_release_and_uses_the_next_activation_for_the_next_chord() {
    use KeyEvent::{Press, Release};
    let controller = Controller::default();
    let first = ActivationKeys {
        leader: Key(F5),
        push: Key(F6),
    };
    let next = ActivationKeys {
        leader: Key(F5),
        push: Key(F7),
    };

    controller.event(Press(first.push), first, false);
    assert_eq!(controller.app_mode(), AppMode::Idle);
    controller.event(Press(first.push), first, true);
    controller.event(Press(Key(KeyA)), next, false);
    controller.event(Release(next.push), next, false);
    assert_eq!(controller.app_mode(), AppMode::Chord);
    controller.event(Release(first.push), next, false);
    assert_eq!(controller.app_mode(), AppMode::Idle);

    for key in [KeyB, KeyC] {
        controller.event(Press(next.push), next, true);
        controller.event(Press(Key(key)), next, false);
        controller.event(Release(next.push), next, false);
        assert_eq!(controller.app_mode(), AppMode::Idle);
    }
    assert_eq!(ran(&controller.handle.input_manager), ["a", "b", "c"]);
}

#[test]
fn controller_quotes_use_the_pinned_gesture_and_submit_on_its_push_release() {
    use KeyEvent::{Press, Release};
    for leader in [Key(F5), Key(KeyL), Key(Escape)] {
        let controller = Controller::default();
        let bindings = ActivationKeys {
            leader,
            push: Key(Tab),
        };
        let changed = ActivationKeys {
            leader: Key(F5),
            push: Key(F6),
        };
        let manager = &controller.handle.input_manager;
        controller.event(Press(bindings.push), bindings, true);
        controller.event(Press(Key(Quote)), bindings, false);
        controller.event(Release(leader), bindings, false);
        controller.event(Release(bindings.push), bindings, false);
        controller.event(Press(changed.push), changed, true);
        assert!(manager.is_inserting());
        controller.event(Press(Key(KeyA)), bindings, false);
        controller.event(Press(leader), bindings, false);
        assert!(manager.is_inserting());
        controller.event(Press(bindings.push), bindings, true);
        assert!(!manager.is_inserting());
        assert_eq!(input(manager).quotes, ["a"]);
        controller.event(Release(bindings.push), bindings, false);
        assert_eq!(controller.app_mode(), AppMode::Idle);
        assert_eq!(ran(manager), ["''"]);
    }
}

#[test]
fn physical_gestures_keep_insert_capture_when_backspace_reopens_a_quote() {
    use KeyEvent::{Press, Release};
    let controller = Controller::default();
    let manager = &controller.handle.input_manager;
    let mut physical = PhysicalKeyboard::default();
    let activation = ActivationKeys {
        leader: Key(MetaRight),
        push: Key(F6),
    };
    physical.set_activation_keys(activation);
    let mut send = |event| controller.capture(&mut physical, event, false);
    send(Press(Key(MetaRight)));
    send(Press(Key(F6)));
    send(Release(Key(MetaRight)));
    send(Press(Key(Quote)));
    send(Release(Key(Quote)));
    send(Release(Key(F6)));
    send(Press(Key(KeyA)));
    send(Release(Key(KeyA)));
    send(Press(Key(MetaRight)));
    send(Press(Key(F6)));
    assert!(!manager.is_inserting());
    send(Release(Key(MetaRight)));
    send(Press(Key(Backspace)));
    send(Release(Key(Backspace)));
    assert!(manager.is_inserting());
    send(Release(Key(F6)));
    assert_eq!(send(Press(Key(KeyB))), KeyEventAction::Consume);
    assert_eq!(input(manager).quotes, ["ab"]);
    send(Release(Key(KeyB)));
    send(Press(Key(MetaRight)));
    send(Press(Key(F6)));
    send(Release(Key(F6)));
    assert_eq!(controller.app_mode(), AppMode::Idle);
    assert_eq!(ran(manager), ["''"]);
}

#[test]
fn a_lost_modifier_release_does_not_turn_the_next_chords_keys_into_shortcuts() {
    use crate::keyboard_state::ModifiersUp;
    use KeyEvent::{Press, Release};
    // 2026-12-09: Fn's release never reached Chord. Every chord after it read its keys
    // as Fn shortcuts, which match nothing, so Chord opened and launched nothing.
    let controller = Controller::default();
    let manager = &controller.handle.input_manager;
    let mut physical = PhysicalKeyboard::default();
    let activation = ActivationKeys {
        leader: Key(F5),
        push: Key(F6),
    };
    physical.set_activation_keys(activation);
    controller.capture(&mut physical, Press(Key(F5)), false);
    let all_up = ModifiersUp::from_keys(Key::MODIFIERS);
    // macOS sets Fn on function keys whether or not it is down.
    let all_but_fn_up =
        ModifiersUp::from_keys(Key::MODIFIERS.into_iter().filter(|key| key.0 != Fn));
    controller.capture(&mut physical, Press(Key(Fn)), false);
    for (event, up) in [
        (Press(Key(F6)), all_but_fn_up),
        (Press(Key(KeyA)), all_up),
        (Release(Key(KeyA)), all_up),
        (Release(Key(F6)), all_but_fn_up),
    ] {
        controller.release_unseen(&mut physical, up, &event);
        let typed_a = event == Press(Key(KeyA));
        controller.capture(&mut physical, event, false);
        if typed_a {
            assert_eq!(input(manager).input, keys("a"));
        }
    }
    assert_eq!(controller.app_mode(), AppMode::Idle);
    assert_eq!(ran(manager), ["a"]);
}

#[test]
fn ordinary_push_autorepeat_types_in_a_quote_after_the_activation_is_released() {
    use KeyEvent::{Press, Release};
    let controller = Controller::default();
    let manager = &controller.handle.input_manager;
    let mut physical = PhysicalKeyboard::default();
    let activation = ActivationKeys {
        leader: Key(F6),
        push: Key(Space),
    };
    physical.set_activation_keys(activation);
    for (event, repeat) in [
        (Press(Key(F6)), false),
        (Press(Key(Space)), false),
        (Press(Key(Quote)), false),
        (Release(Key(Quote)), false),
        (Press(Key(Space)), true),
        (Release(Key(F6)), false),
        (Release(Key(Space)), false),
        (Press(Key(Space)), false),
        (Press(Key(Space)), true),
        (Release(Key(Space)), false),
    ] {
        controller.capture(&mut physical, event, repeat);
    }
    assert_eq!(input(manager).quotes, ["  "]);
}

/// Caps Lock + Space as Leader and Push, with `modifier` the Instant Mode key.
fn instant_setup(modifier: InstantModeModifier) -> (Controller, PhysicalKeyboard) {
    let controller = Controller::default();
    controller.instant_modifier.set(modifier);
    let mut physical = PhysicalKeyboard::default();
    physical.set_instant_mode_modifier(modifier);
    (controller, physical)
}

/// Presses and releases `key`.
fn tap_key(send: &mut impl FnMut(KeyEvent) -> KeyEventAction, key: KeyMappingCode) {
    send(KeyEvent::Press(Key(key)));
    send(KeyEvent::Release(Key(key)));
}

#[test]
fn caps_and_command_run_each_key_at_once_after_a_locked_global_first_key() {
    use KeyEvent::{Press, Release};
    let (controller, mut physical) = instant_setup(InstantModeModifier::MetaRight);
    let manager = &controller.handle.input_manager;
    let mut send = |event| controller.capture(&mut physical, event, false);
    send(Press(Key(CapsLock)));
    assert_eq!(send(Press(Key(MetaRight))), KeyEventAction::Consume);
    assert_eq!(controller.app_mode(), AppMode::Chord);
    assert_eq!(input(manager).instant_mode, Some(true));
    send(Release(Key(CapsLock)));
    tap_key(&mut send, Minus);
    assert_eq!(input(manager).input, keys("-"));
    assert_eq!(input(manager).blocks, [1]);
    for key in [KeyA, KeyB, KeyA] {
        assert_eq!(send(Press(Key(key))), KeyEventAction::Consume);
        send(Press(Key(key))); // held-key repeat does not run again
        send(Release(Key(key)));
    }
    // Only the first key locks: a second symbol runs too.
    tap_key(&mut send, Minus);
    assert_eq!(input(manager).input, keys("-"));
    assert_eq!(send(Release(Key(MetaRight))), KeyEventAction::Consume);
    assert_eq!(controller.app_mode(), AppMode::Idle);
    assert_eq!(ran(manager), ["-a", "-b", "-a", "--"]);
    assert!(manager.runs.lock().iter().all(|(_, hold, _)| *hold));
    // Command+key is an ordinary shortcut again.
    assert_eq!(send(Press(Key(MetaRight))), KeyEventAction::Forward);
    assert_eq!(send(Press(Key(KeyC))), KeyEventAction::Forward);
}

#[test]
fn letter_keys_lock_nothing_and_run_alone() {
    use KeyEvent::{Press, Release};
    let (controller, mut physical) = instant_setup(InstantModeModifier::MetaRight);
    let manager = &controller.handle.input_manager;
    let mut send = |event| controller.capture(&mut physical, event, false);
    send(Press(Key(CapsLock)));
    send(Press(Key(MetaRight)));
    for key in [KeyG, KeyD, KeyG] {
        tap_key(&mut send, key);
    }
    assert!(input(manager).blocks.is_empty());
    send(Release(Key(MetaRight)));
    assert_eq!(ran(manager), ["g", "d", "g"]);
}

#[test]
fn holding_space_buffers_keys_that_run_when_it_comes_up_and_the_chord_goes_on() {
    use KeyEvent::{Press, Release};
    let (controller, mut physical) = instant_setup(InstantModeModifier::MetaRight);
    let manager = &controller.handle.input_manager;
    let mut send = |event| controller.capture(&mut physical, event, false);
    send(Press(Key(CapsLock)));
    send(Press(Key(MetaRight)));
    tap_key(&mut send, Minus);
    assert_eq!(send(Press(Key(Space))), KeyEventAction::Consume);
    assert_eq!(input(manager).instant_mode, Some(false));
    tap_key(&mut send, KeyW);
    tap_key(&mut send, KeyM);
    assert!(ran(manager).is_empty());
    assert_eq!(send(Release(Key(Space))), KeyEventAction::Consume);
    assert_eq!(controller.app_mode(), AppMode::Chord);
    assert_eq!(input(manager).instant_mode, Some(true));
    assert_eq!(input(manager).input, keys("-"));
    tap_key(&mut send, KeyA);
    // Space with nothing typed runs nothing.
    send(Press(Key(Space)));
    send(Release(Key(Space)));
    send(Release(Key(MetaRight)));
    assert_eq!(controller.app_mode(), AppMode::Idle);
    assert_eq!(ran(manager), ["-wm", "-a"]);
    assert_eq!(
        manager
            .runs
            .lock()
            .iter()
            .map(|(_, hold, _)| *hold)
            .collect::<Vec<_>>(),
        [false, true]
    );
}

#[test]
fn command_during_caps_space_takes_over_and_locks_only_the_first_key() {
    use KeyEvent::{Press, Release};
    let (controller, mut physical) = instant_setup(InstantModeModifier::MetaRight);
    let manager = &controller.handle.input_manager;
    let mut send = |event| controller.capture(&mut physical, event, false);
    send(Press(Key(CapsLock)));
    send(Press(Key(Space)));
    send(Release(Key(CapsLock)));
    tap_key(&mut send, Minus);
    tap_key(&mut send, KeyW);
    assert_eq!(send(Press(Key(MetaRight))), KeyEventAction::Consume);
    assert_eq!(input(manager).blocks, [1]);
    assert_eq!(input(manager).instant_mode, Some(false));
    // Space is still held: keys go on buffering, and run when it comes up.
    tap_key(&mut send, KeyM);
    assert!(ran(manager).is_empty());
    send(Release(Key(Space)));
    assert_eq!(controller.app_mode(), AppMode::Chord);
    tap_key(&mut send, KeyA);
    // Command is Push now: lifting it ends the chord.
    send(Release(Key(MetaRight)));
    assert_eq!(controller.app_mode(), AppMode::Idle);
    assert_eq!(ran(manager), ["-wm", "-a"]);
    assert_eq!(send(Press(Key(Space))), KeyEventAction::Forward);
}

#[test]
fn lifting_and_pressing_command_again_with_space_held_locks_everything_typed() {
    use KeyEvent::{Press, Release};
    let (controller, mut physical) = instant_setup(InstantModeModifier::MetaRight);
    let manager = &controller.handle.input_manager;
    let mut send = |event| controller.capture(&mut physical, event, false);
    send(Press(Key(CapsLock)));
    send(Press(Key(MetaRight)));
    send(Release(Key(CapsLock)));
    tap_key(&mut send, Minus);
    send(Press(Key(Space)));
    tap_key(&mut send, KeyR);
    // Lifting Command with Space held gives the chord back to Space.
    assert_eq!(send(Release(Key(MetaRight))), KeyEventAction::Consume);
    assert_eq!(controller.app_mode(), AppMode::Chord);
    assert_eq!(input(manager).instant_mode, Some(false));
    send(Press(Key(MetaRight)));
    assert_eq!(input(manager).input, keys("-r"));
    assert_eq!(input(manager).blocks, [2]);
    // Nothing loose to run.
    send(Release(Key(Space)));
    assert!(ran(manager).is_empty());
    assert_eq!(input(manager).instant_mode, Some(true));
    for key in [Equal, Equal, Minus] {
        tap_key(&mut send, key);
    }
    assert_eq!(ran(manager), ["-r=", "-r=", "-r-"]);
    // Again, to lock something else: Backspace takes the whole lock back.
    send(Press(Key(Space)));
    tap_key(&mut send, Backspace);
    assert!(input(manager).input.is_empty());
    tap_key(&mut send, Minus);
    tap_key(&mut send, KeyM);
    send(Release(Key(MetaRight)));
    send(Press(Key(MetaRight)));
    assert_eq!(input(manager).input, keys("-m"));
    assert_eq!(input(manager).blocks, [2]);
    send(Release(Key(Space)));
    tap_key(&mut send, Equal);
    send(Release(Key(MetaRight)));
    assert_eq!(controller.app_mode(), AppMode::Idle);
    assert_eq!(ran(manager), ["-r=", "-r=", "-r-", "-m="]);
}

#[test]
fn lifting_command_with_space_held_leaves_space_to_run_and_end_the_chord() {
    use KeyEvent::{Press, Release};
    let (controller, mut physical) = instant_setup(InstantModeModifier::MetaRight);
    let manager = &controller.handle.input_manager;
    let mut send = |event| controller.capture(&mut physical, event, false);
    send(Press(Key(CapsLock)));
    send(Press(Key(Space)));
    tap_key(&mut send, Minus);
    send(Press(Key(MetaRight)));
    tap_key(&mut send, KeyW);
    send(Release(Key(MetaRight)));
    assert_eq!(controller.app_mode(), AppMode::Chord);
    tap_key(&mut send, KeyA);
    send(Release(Key(CapsLock)));
    assert_eq!(send(Release(Key(Space))), KeyEventAction::Consume);
    assert_eq!(controller.app_mode(), AppMode::Idle);
    assert_eq!(ran(manager), ["-wa"]);
}

#[test]
fn escape_backspace_and_a_failed_run_keep_instant_mode() {
    use KeyEvent::{Press, Release};
    let (controller, mut physical) = instant_setup(InstantModeModifier::MetaRight);
    let manager = &controller.handle.input_manager;
    let mut send = |event| controller.capture(&mut physical, event, false);
    send(Press(Key(CapsLock)));
    send(Press(Key(MetaRight)));
    tap_key(&mut send, Minus);
    tap_key(&mut send, Escape);
    assert!(input(manager).input.is_empty());
    assert!(input(manager).blocks.is_empty());
    assert_eq!(input(manager).instant_mode, Some(true));
    tap_key(&mut send, Slash);
    send(Press(Key(Space)));
    tap_key(&mut send, KeyW);
    tap_key(&mut send, Backspace); // the buffered key
    assert_eq!(input(manager).input, keys("/"));
    tap_key(&mut send, Backspace); // then the lock
    assert!(input(manager).input.is_empty());
    send(Release(Key(Space)));
    tap_key(&mut send, Minus);
    manager.fail_next.store(true, Ordering::SeqCst);
    tap_key(&mut send, KeyZ);
    assert_eq!(input(manager).input, keys("-"));
    assert!(input(manager).error.is_some());
    tap_key(&mut send, KeyA);
    assert!(input(manager).error.is_none());
    send(Release(Key(MetaRight)));
    assert_eq!(ran(manager), ["-z", "-a"]);
    assert_eq!(input(manager), ChordInputState::default());
}

#[test]
fn other_modifiers_with_command_are_other_combinations() {
    use KeyEvent::{Press, Release};
    let (controller, mut physical) = instant_setup(InstantModeModifier::MetaRight);
    let manager = &controller.handle.input_manager;
    let mut send = |event| controller.capture(&mut physical, event, false);
    send(Press(Key(CapsLock)));
    send(Press(Key(MetaRight)));
    tap_key(&mut send, Minus);
    // Shift is not among them: with it, keys type a block, as anywhere in a chord.
    for modifier in [ControlLeft, MetaLeft, AltLeft, Fn] {
        send(Press(Key(modifier)));
        tap_key(&mut send, KeyA);
        send(Release(Key(modifier)));
        assert!(ran(manager).is_empty(), "{modifier:?}");
    }
    tap_key(&mut send, KeyA);
    assert_eq!(ran(manager), ["-a"]);
}

#[test]
fn every_instant_mode_key_works_the_same() {
    use InstantModeModifier as M;
    use KeyEvent::{Press, Release};
    for (modifier, key) in [
        (M::Shift, ShiftLeft),
        (M::ShiftRight, ShiftRight),
        (M::Alt, AltLeft),
        (M::ControlRight, ControlRight),
        (M::Meta, MetaLeft),
    ] {
        let (controller, mut physical) = instant_setup(modifier);
        let manager = &controller.handle.input_manager;
        let mut send = |event| controller.capture(&mut physical, event, false);
        send(Press(Key(CapsLock)));
        send(Press(Key(key)));
        assert_eq!(controller.app_mode(), AppMode::Chord, "{modifier:?}");
        tap_key(&mut send, Minus);
        tap_key(&mut send, KeyA);
        send(Press(Key(Space)));
        tap_key(&mut send, KeyW);
        tap_key(&mut send, KeyB);
        send(Release(Key(Space)));
        send(Release(Key(key)));
        assert_eq!(controller.app_mode(), AppMode::Idle, "{modifier:?}");
        assert_eq!(ran(manager), ["-a", "-wb"], "{modifier:?}");
    }
}

#[test]
fn macro_escapes_buffered_with_space_expand_after_the_lock() {
    use KeyEvent::{Press, Release};
    let (controller, mut physical) = instant_setup(InstantModeModifier::MetaRight);
    let manager = &controller.handle.input_manager;
    let mut send = |event| controller.capture(&mut physical, event, false);
    send(Press(Key(CapsLock)));
    send(Press(Key(MetaRight)));
    tap_key(&mut send, Minus);
    send(Press(Key(Space)));
    for key in [Backslash, KeyU, KeyP, Tab] {
        tap_key(&mut send, key);
    }
    assert_eq!(
        input(manager).input,
        [keys("-"), vec![Key(ArrowUp)]].concat()
    );
    send(Release(Key(Space)));
    assert_eq!(ran(manager), [r"-\up"]);
    assert_eq!(input(manager).input, keys("-"));
}
