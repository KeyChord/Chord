//! The real ChordInputManager::handle_key_event and buffer helpers, extracted by
//! build.rs without changes. Only app services and execution are simulated.
use crate::{
    instant_mode::{InstantInput, handle_instant_key_event},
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
        _: &[Key],
        _: &[String],
        _: &[ChordEventTrigger],
        _: Option<&ChordKeyboardEvent>,
    ) -> Result<()> {
        Ok(())
    }
    fn run_dispatch(&self, _: (), _: bool) -> Result<()> {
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
/// Shift as the Instant Mode key, which most of these cases were written for.
fn shift_manager() -> ChordInputManager {
    manager_with(InstantModeModifier::Shift)
}
fn manager_with(modifier: InstantModeModifier) -> ChordInputManager {
    let manager = ChordInputManager::default();
    manager.begin(ActivationKeys::default(), &[], modifier, false);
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
fn keyboard_entry_handles_both_orders_and_immediate_actions_without_buffer_growth() {
    for shift_first in [false, true] {
        let manager = shift_manager();
        if shift_first {
            press(&manager, ShiftLeft);
            tap(&manager, Minus);
        } else {
            tap(&manager, Minus);
            press(&manager, ShiftLeft);
        }
        assert_eq!(input(&manager).input, keys("-"));
        assert_eq!(input(&manager).instant_mode, Some(true));
        for _ in 0..3 {
            press(&manager, KeyA);
            assert_eq!(input(&manager).input, keys("-"));
            press(&manager, KeyA); // held-key repeat does not execute again
            release(&manager, KeyA);
        }
        assert_eq!(ran(&manager), ["-a", "-a", "-a"]);
        assert!(
            manager
                .runs
                .lock()
                .iter()
                .all(|(_, hold, event)| *hold && event.shift_key && !event.repeat)
        );
    }
}

#[test]
fn keyboard_entry_buffers_multiple_keys_and_executes_once_on_shift_across_cycles() {
    let manager = shift_manager();
    text(&manager, "-wm");
    press(&manager, ShiftLeft);
    for suffix in ["ab", "cd", "ef"] {
        release(&manager, ShiftLeft);
        text(&manager, suffix);
        assert_eq!(input(&manager).input, keys(&format!("-wm{suffix}")));
        press(&manager, ShiftLeft);
        assert_eq!(input(&manager).input, keys("-wm"));
        assert_eq!(input(&manager).blocks, [3]);
        assert_eq!(
            input(&manager).selected_input_event.unwrap().input,
            keys(&format!("-wm{suffix}"))
        );
        press(&manager, ShiftLeft);
        press(&manager, ShiftRight);
        release(&manager, ShiftLeft);
        assert_eq!(input(&manager).instant_mode, Some(true));
        release(&manager, ShiftRight);
        press(&manager, ShiftLeft); // empty suffix
    }
    release(&manager, Space); // prefix alone is not executable
    assert_eq!(ran(&manager), ["-wmab", "-wmcd", "-wmef"]);
    assert!(manager.runs.lock().iter().all(|(_, hold, _)| !hold));
}

#[test]
fn keyboard_entry_supports_shift_carried_in_and_both_near_simultaneous_orders() {
    for order in [[Minus, ShiftLeft], [ShiftLeft, Minus]] {
        let manager = shift_manager();
        for key in order {
            press(&manager, key);
        }
        release(&manager, Minus);
        tap(&manager, Slash);
        assert_eq!(ran(&manager), ["-/"]);
        assert_eq!(input(&manager).input, keys("-"));
    }
    let manager = shift_manager();
    manager.begin(
        ActivationKeys::default(),
        &[Key(ShiftRight)],
        InstantModeModifier::Shift,
        false,
    );
    tap(&manager, Minus);
    tap(&manager, Semicolon);
    assert_eq!(ran(&manager), ["-;"]);
}

#[test]
fn keyboard_entry_preserves_cancel_backspace_reset_and_failed_action_lock() {
    for cancel in [Escape, Backspace] {
        // Shift+Backspace is the existing clear control
        let manager = shift_manager();
        tap(&manager, Minus);
        press(&manager, ShiftLeft);
        tap(&manager, cancel);
        assert_eq!(input(&manager).instant_mode, None);
        assert!(input(&manager).input.is_empty());
        release(&manager, ShiftLeft);
        text(&manager, "ab");
        release(&manager, Space);
        assert_eq!(ran(&manager), ["ab"]);
    }
    let manager = shift_manager();
    tap(&manager, Minus);
    press(&manager, ShiftLeft);
    release(&manager, ShiftLeft);
    text(&manager, "ab");
    tap(&manager, Backspace);
    assert_eq!(input(&manager).input, keys("-a"));
    tap(&manager, Backspace); // suffix gone, lock remains
    assert_eq!(input(&manager).instant_mode, Some(false));
    tap(&manager, Backspace); // remove the locked block
    assert_eq!(input(&manager).instant_mode, None);
    tap(&manager, Minus);
    press(&manager, ShiftLeft);
    manager.fail_next.store(true, Ordering::SeqCst);
    tap(&manager, KeyZ);
    assert_eq!(input(&manager).input, keys("-"));
    assert_eq!(input(&manager).instant_mode, Some(true));
    assert!(input(&manager).error.is_some());
    tap(&manager, KeyA);
    assert_eq!(ran(&manager), ["-z", "-a"]);
    assert!(input(&manager).error.is_none());
    manager.reset().unwrap();
    assert_eq!(input(&manager), ChordInputState::default());
}

#[test]
fn keyboard_entry_preserves_local_blocks_meta_config_and_insert_modes() {
    let manager = shift_manager();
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
    for prefix in ["0", "12", "`d5`"] {
        manager.reset().unwrap();
        text(&manager, prefix);
        press(&manager, ShiftLeft);
        assert_eq!(input(&manager).instant_mode, None);
    }
    manager.reset().unwrap();
    press(&manager, ShiftLeft);
    tap(&manager, Quote);
    assert!(input(&manager).inserting);
    assert_eq!(input(&manager).instant_mode, None);
}

#[test]
fn keyboard_entry_preserves_original_lock_when_expanding_suffix_escapes() {
    let manager = shift_manager();
    text(&manager, "-w");
    press(&manager, ShiftLeft);
    release(&manager, ShiftLeft);
    tap(&manager, Backslash);
    tap(&manager, KeyU);
    tap(&manager, KeyP);
    tap(&manager, Tab);
    assert_eq!(
        input(&manager).input,
        [keys("-w"), vec![Key(ArrowUp)]].concat()
    );
    press(&manager, ShiftLeft);
    assert_eq!(ran(&manager), [r"-w\up"]);
    assert_eq!(input(&manager).input, keys("-w"));
    assert_eq!(input(&manager).blocks, [2]);
}

#[test]
fn keyboard_entry_ignores_non_shift_modifiers_and_keeps_empty_suffix_inert() {
    let manager = shift_manager();
    tap(&manager, Minus);
    press(&manager, ShiftLeft);
    for modifier in [ControlLeft, MetaLeft, AltLeft, Fn] {
        press(&manager, modifier);
        tap(&manager, KeyA);
        release(&manager, modifier);
        assert!(ran(&manager).is_empty());
        assert_eq!(input(&manager).input, keys("-"));
    }
    for _ in 0..4 {
        release(&manager, ShiftLeft);
        press(&manager, ShiftLeft);
    }
    release(&manager, Space);
    assert!(ran(&manager).is_empty());
}

#[test]
fn keyboard_entry_defaults_to_the_platform_key_and_follows_the_chosen_one() {
    let unconfigured = ChordInputManager::default();
    assert_eq!(
        unconfigured.sequence.lock().keys.instant_modifier,
        InstantModeModifier::default()
    );
    use InstantModeModifier::*;
    for modifier in [Meta, Shift, Alt, Control] {
        let [left, right] = modifier.keys() else {
            unreachable!("{modifier:?} has both sides")
        };
        let (left, right) = (left.0, right.0);
        let manager = manager_with(modifier);
        text(&manager, "-w");
        press(&manager, left);
        tap(&manager, KeyA);
        press(&manager, KeyA);
        press(&manager, KeyA); // held-key repeat does not execute again
        release(&manager, KeyA);
        release(&manager, left);
        text(&manager, "bc");
        press(&manager, right);
        assert_eq!(input(&manager).input, keys("-w"), "{modifier:?}");
        assert_eq!(input(&manager).instant_mode, Some(true));
        release(&manager, right);
        release(&manager, Space); // the prefix alone is not executable
        assert_eq!(ran(&manager), ["-wa", "-wa", "-wbc"], "{modifier:?}");
    }
}

#[test]
fn keyboard_entry_with_command_leaves_shift_to_its_blocks() {
    let manager = manager_with(InstantModeModifier::Meta);
    // Shift after a global prefix types a block, as before Instant Mode.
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

    // Command first, then the prefix key.
    let manager = manager_with(InstantModeModifier::Meta);
    press(&manager, MetaLeft);
    tap(&manager, Minus);
    tap(&manager, Slash);
    // Shift with Command held is another combination.
    press(&manager, ShiftLeft);
    tap(&manager, KeyA);
    release(&manager, ShiftLeft);
    assert_eq!(ran(&manager), ["-/"]);
    assert_eq!(input(&manager).input, keys("-"));

    // A Shift block typed while buffering stays with the lock and can be removed again.
    release(&manager, MetaLeft);
    press(&manager, ShiftLeft);
    tap(&manager, KeyW);
    release(&manager, ShiftLeft);
    text(&manager, "b");
    press(&manager, MetaLeft);
    assert_eq!(ran(&manager), ["-/", "-wb"]);
    assert_eq!(input(&manager).input, keys("-w"));
    assert_eq!(input(&manager).instant_mode, Some(true));
    release(&manager, MetaLeft);
    tap(&manager, Backspace);
    assert_eq!(input(&manager).input, keys("-"));
    assert_eq!(input(&manager).instant_mode, Some(false));
    press(&manager, MetaLeft);
    tap(&manager, KeyC);
    assert_eq!(ran(&manager), ["-/", "-wb", "-c"]);
}

#[test]
fn custom_push_release_submits_and_leader_presses_execute_and_repeat() {
    // Both roles would otherwise change how the input is interpreted.
    let manager = ChordInputManager::default();
    let keys = ActivationKeys {
        leader: Some(Key(Backspace)),
        push: Key(ShiftRight),
    };
    manager.begin(keys, &[Key(ShiftRight)], InstantModeModifier::Shift, false);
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
        leader: Some(Key(MetaRight)),
        push: Key(ControlLeft),
    };
    manager.begin(
        keys,
        &[Key(MetaRight), Key(ControlLeft)],
        InstantModeModifier::Meta,
        false,
    );
    text(&manager, "-w");
    assert_eq!(input(&manager).instant_mode, None);
    press(&manager, MetaLeft);
    tap(&manager, KeyA);
    assert_eq!(ran(&manager), ["-wa"]);
    let runs = manager.runs.lock();
    assert!(runs[0].2.meta_key && !runs[0].2.ctrl_key);
}

#[test]
fn push_alone_can_start_successive_chords_with_an_ordinary_control_as_push() {
    let manager = ChordInputManager::default();
    for push in [Tab, Escape, Quote, KeyJ, ControlRight] {
        let activation = ActivationKeys {
            leader: None,
            push: Key(push),
        };
        manager.begin(activation, &[], InstantModeModifier::Meta, false);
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
}
#[derive(Default)]
struct ControllerHandle(ChordInputManager);
impl ControllerHandle {
    fn app_state(&self) -> &Self {
        self
    }
    fn keyboard(&self) -> &Self {
        self
    }
    fn on_normal_mode_started(&self, _: ActivationKeys, _: Option<bool>) {}
    fn chord_mode_manager(&self) -> &ChordInputManager {
        &self.0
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
        instant: Option<InstantModeModifier>,
    ) -> Result<()> {
        self.mode.set(AppMode::Chord);
        self.handle.0.begin(
            activation,
            held_modifiers,
            instant.unwrap_or(InstantModeModifier::Meta),
            instant.is_some(),
        );
        Ok(())
    }
    fn set_idle_mode(&self) -> Result<()> {
        self.mode.set(AppMode::Idle);
        self.handle.0.reset()
    }
    fn capture(
        &self,
        physical: &mut PhysicalKeyboard,
        event: KeyEvent,
        repeat: bool,
    ) -> KeyEventAction {
        let (action, input) = physical.capture(event, repeat, None);
        if let Some(input) = input {
            self.handle_key_event(&input).unwrap();
            physical.processed(
                &input,
                self.app_mode() == AppMode::Chord,
                self.handle.0.is_inserting(),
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
                self.handle.0.is_inserting(),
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
        leader: None,
        push: Key(F6),
    };
    let next = ActivationKeys {
        leader: None,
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
    assert_eq!(ran(&controller.handle.0), ["a", "b", "c"]);
}

#[test]
fn controller_quotes_use_the_pinned_gesture_and_submit_on_its_push_release() {
    use KeyEvent::{Press, Release};
    for leader in [None, Some(Key(KeyL)), Some(Key(Escape))] {
        let controller = Controller::default();
        let bindings = ActivationKeys {
            leader,
            push: Key(Tab),
        };
        let changed = ActivationKeys {
            leader: None,
            push: Key(F6),
        };
        let manager = &controller.handle.0;
        controller.event(Press(bindings.push), bindings, true);
        controller.event(Press(Key(Quote)), bindings, false);
        if let Some(leader) = leader {
            controller.event(Release(leader), bindings, false);
        }
        controller.event(Release(bindings.push), bindings, false);
        controller.event(Press(changed.push), changed, true);
        assert!(manager.is_inserting());
        controller.event(Press(Key(KeyA)), bindings, false);
        if let Some(leader) = leader {
            controller.event(Press(leader), bindings, false);
            assert!(manager.is_inserting());
        }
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
    let manager = &controller.handle.0;
    let mut physical = PhysicalKeyboard::default();
    let activation = ActivationKeys {
        leader: Some(Key(MetaRight)),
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
    let manager = &controller.handle.0;
    let mut physical = PhysicalKeyboard::default();
    let activation = ActivationKeys {
        leader: None,
        push: Key(F6),
    };
    physical.set_activation_keys(activation);
    let all_up = ModifiersUp::from_keys(Key::modifiers());
    // macOS sets Fn on function keys whether or not it is down.
    let all_but_fn_up =
        ModifiersUp::from_keys(Key::modifiers().into_iter().filter(|key| key.0 != Fn));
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
    let manager = &controller.handle.0;
    let mut physical = PhysicalKeyboard::default();
    let activation = ActivationKeys {
        leader: Some(Key(F6)),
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

fn instant_keyboard(require_key: bool, modifier: InstantModeModifier) -> PhysicalKeyboard {
    let mut physical = PhysicalKeyboard::default();
    physical.set_instant_activation(
        InstantActivation {
            enabled: true,
            require_key,
        },
        modifier,
    );
    physical
}

#[test]
fn command_space_then_a_prefix_runs_each_key_until_space_is_released() {
    use KeyEvent::{Press, Release};
    let controller = Controller::default();
    let manager = &controller.handle.0;
    let mut physical = instant_keyboard(true, InstantModeModifier::Meta);
    let mut send = |event| controller.capture(&mut physical, event, false);
    // Right thumb on Command, left thumb on Space.
    send(Press(Key(MetaRight)));
    assert_eq!(send(Press(Key(Space))), KeyEventAction::Defer);
    assert_eq!(controller.app_mode(), AppMode::Idle);
    assert_eq!(send(Press(Key(Minus))), KeyEventAction::Discard);
    assert_eq!(controller.app_mode(), AppMode::Chord);
    assert_eq!(input(manager).input, keys("-"));
    assert_eq!(input(manager).instant_mode, Some(true));
    send(Release(Key(Minus)));
    for key in [KeyA, KeyB, KeyA] {
        assert_eq!(send(Press(Key(key))), KeyEventAction::Consume);
        send(Release(Key(key)));
    }
    // Lifting Command buffers keys; pressing it again runs them once.
    send(Release(Key(MetaRight)));
    assert_eq!(controller.app_mode(), AppMode::Chord);
    assert_eq!(input(manager).instant_mode, Some(false));
    send(Press(Key(KeyC)));
    send(Release(Key(KeyC)));
    send(Press(Key(KeyD)));
    send(Release(Key(KeyD)));
    send(Press(Key(MetaRight)));
    send(Release(Key(MetaRight)));
    assert_eq!(send(Release(Key(Space))), KeyEventAction::Consume);
    assert_eq!(controller.app_mode(), AppMode::Idle);
    assert_eq!(ran(manager), ["-a", "-b", "-a", "-cd"]);
    // The next Command+key is an ordinary shortcut again.
    assert_eq!(send(Press(Key(MetaRight))), KeyEventAction::Forward);
    assert_eq!(send(Press(Key(KeyC))), KeyEventAction::Forward);
}

#[test]
fn without_waiting_a_multikey_prefix_is_typed_with_command_lifted() {
    use KeyEvent::{Press, Release};
    let controller = Controller::default();
    let manager = &controller.handle.0;
    let mut physical = instant_keyboard(false, InstantModeModifier::Meta);
    let mut send = |event| controller.capture(&mut physical, event, false);
    send(Press(Key(MetaLeft)));
    assert_eq!(send(Press(Key(Space))), KeyEventAction::Consume);
    assert_eq!(controller.app_mode(), AppMode::Chord);
    send(Release(Key(MetaLeft)));
    for key in [Minus, KeyW] {
        send(Press(Key(key)));
        send(Release(Key(key)));
    }
    send(Press(Key(MetaLeft)));
    assert_eq!(input(manager).input, keys("-w"));
    assert_eq!(input(manager).instant_mode, Some(true));
    send(Press(Key(KeyA)));
    send(Release(Key(KeyA)));
    send(Release(Key(MetaLeft)));
    send(Release(Key(Space)));
    assert_eq!(controller.app_mode(), AppMode::Idle);
    assert_eq!(ran(manager), ["-wa"]);
}

#[test]
fn shift_space_types_a_space_unless_a_shifted_key_follows() {
    use KeyEvent::{Press, Release};
    let controller = Controller::default();
    let manager = &controller.handle.0;
    let mut physical = instant_keyboard(true, InstantModeModifier::Shift);
    let mut send = |event| controller.capture(&mut physical, event, false);
    // "I am": the space is typed as Space comes up.
    send(Press(Key(ShiftLeft)));
    assert_eq!(send(Press(Key(KeyI))), KeyEventAction::Forward);
    send(Release(Key(KeyI)));
    assert_eq!(send(Press(Key(Space))), KeyEventAction::Defer);
    assert_eq!(send(Release(Key(ShiftLeft))), KeyEventAction::Defer);
    assert_eq!(
        send(Release(Key(Space))),
        KeyEventAction::Replay { forward: true }
    );
    assert_eq!(send(Press(Key(KeyA))), KeyEventAction::Forward);
    send(Release(Key(KeyA)));
    assert_eq!(controller.app_mode(), AppMode::Idle);
    // Shift+Space then Shift+Minus: Instant Mode on `-`.
    send(Press(Key(ShiftRight)));
    send(Press(Key(Space)));
    send(Press(Key(Minus)));
    send(Release(Key(Minus)));
    send(Press(Key(Slash)));
    send(Release(Key(Slash)));
    send(Release(Key(ShiftRight)));
    assert_eq!(controller.app_mode(), AppMode::Chord);
    send(Release(Key(Space)));
    assert_eq!(controller.app_mode(), AppMode::Idle);
    assert_eq!(ran(manager), ["-/"]);
}
