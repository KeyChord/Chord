use crate::models::{
    ActivationKeys, CapsActivation, CapsActivationMode, CapturedKeyEvent, InstantActivation,
    InstantModeModifier, Key, KeyEvent, KeyEventAction,
};
use crate::state::KeyboardObservable;
use keycode::KeyMappingCode::{Backspace, CapsLock, Equal, Quote, ShiftLeft, ShiftRight, Tab};
use nject::injectable;
use parking_lot::{Mutex, MutexGuard};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, SyncSender};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Default)]
pub(crate) struct PhysicalPress {
    /// Forwarded presses have no owner. A swallowed press belongs to one gesture.
    owner: Option<u64>,
    /// This down participated in a pinned activation. A delayed shortcut may run
    /// after Push is up while the original Leader is still physically down.
    pub(crate) activation_role: bool,
}

impl PhysicalPress {
    pub(crate) fn forwarded(self) -> bool {
        self.owner.is_none()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LeaderEvidence {
    PhysicalKeys,
    /// A remote macOS keyboard may report Control only in the Space event's flags.
    ControlSpace,
    /// A Carbon hotkey sees Caps while the tap cannot observe other keys' releases.
    BlindCaps,
}

/// The modifier keys an input event shows are up.
///
/// Chord learns that a modifier is held from its press and that it is free again from
/// its release. A release can fail to arrive: a keyboard disconnects with the key
/// down, a virtual keyboard drops a report, Secure Input or another event tap hides
/// it, or macOS reports the change on an event that names no modifier key. The
/// modifier would then stay held for Chord alone, and every key after it would mean
/// a shortcut to Chord and an ordinary key to every other app. But macOS stamps every
/// event from a keyboard with the modifiers held at that moment, so the next event
/// shows the release Chord missed (see `PhysicalKeyboard::release_unseen_modifiers`).
///
/// It only ever says a modifier is up, never that one is down: a phantom modifier
/// cannot come from here. macOS sets the Fn flag on arrows and function keys with Fn
/// up, and flags another process posts describe no keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ModifiersUp(u16);

impl ModifiersUp {
    /// The event says nothing about the modifiers.
    pub(crate) const UNKNOWN: Self = Self(0);

    pub(crate) fn from_keys(keys: impl IntoIterator<Item = Key>) -> Self {
        keys.into_iter().fold(Self::UNKNOWN, Self::with)
    }

    /// Also shows `key` up. A key that is not a modifier is left out.
    pub(crate) fn with(self, key: Key) -> Self {
        match Key::MODIFIERS.iter().position(|modifier| *modifier == key) {
            Some(index) => Self(self.0 | 1 << index),
            None => self,
        }
    }

    pub(crate) fn contains(self, key: Key) -> bool {
        Key::MODIFIERS
            .iter()
            .position(|modifier| *modifier == key)
            .is_some_and(|index| self.0 & 1 << index != 0)
    }
}

fn is_modifier(key: Key) -> bool {
    Key::MODIFIERS.contains(&key)
}

/// What `PhysicalKeyboard::release_unseen_modifiers` did.
#[derive(Default)]
pub(crate) struct UnseenReleases {
    /// The modifiers it released.
    pub(crate) keys: Vec<Key>,
    /// What the releases hand the controller, to queue in this order before the event.
    pub(crate) inputs: Vec<CapturedKeyEvent>,
}

#[derive(Clone, Copy)]
pub(crate) struct InputStamp {
    pub(crate) arrived: Instant,
    pub(crate) event_ns: Option<u64>,
    pub(crate) source_pid: i64,
    pub(crate) modified: bool,
    /// What the event's own modifier flags say (see `ModifiersUp`).
    pub(crate) modifiers_up: ModifiersUp,
}

impl InputStamp {
    fn follows_within(self, earlier: Self, window_ms: u32) -> bool {
        let gap = match (self.event_ns, earlier.event_ns) {
            (Some(end), Some(start)) => end.checked_sub(start).map(Duration::from_nanos),
            _ => self.arrived.checked_duration_since(earlier.arrived),
        };
        self.source_pid == earlier.source_pid
            && gap.is_some_and(|gap| gap <= Duration::from_millis(u64::from(window_ms)))
    }
}

#[derive(Clone, Copy)]
struct CapsPress {
    stamp: InputStamp,
    /// The prior lock state is available when Chord captured the physical key.
    prior_lock: Option<bool>,
}

/// State shared by native listeners. Hold this lock through the nonblocking enqueue so
/// that the controller receives events in exactly the order capture observed them.
#[derive(Default)]
pub(crate) struct PhysicalKeyboard {
    configured: ActivationKeys,
    active: Option<ActivationKeys>,
    instant_activation: InstantActivation,
    instant_modifier: InstantModeModifier,
    /// Push went down with the Instant Mode key alone and is held back (see
    /// `InstantActivation::require_key`) until the next event says what it was.
    pending_instant: Option<InstantModeModifier>,
    /// The press held back goes to the focused app after all; the action for the next
    /// event the tap answers replays it (see `KeyEventAction::Replay`).
    replay_due: bool,
    gesture: u64,
    held: HashMap<Key, PhysicalPress>,
    caps_armed: bool,
    caps_activation: CapsActivation,
    pending_caps: Option<CapsPress>,
    /// Buffer edits that can open or reopen a quote but have not reached the controller.
    pending_quote_edits: usize,
    inserting: bool,
    overflowed: bool,
}

impl PhysicalKeyboard {
    /// Releases the modifiers held here that `up` shows were released while Chord could
    /// not see it (see `ModifiersUp`), except `event_key`, whose own event reports its
    /// change. Call it before capturing the event that carries `up`, so the event and
    /// every key after it are read with the modifiers macOS says are held.
    pub(crate) fn release_unseen_modifiers(
        &mut self,
        up: ModifiersUp,
        event_key: Option<Key>,
    ) -> UnseenReleases {
        // Allocates only when there is something to release.
        let mut keys: Vec<Key> = self
            .held
            .keys()
            .copied()
            .filter(|key| Some(*key) != event_key && up.contains(*key))
            .collect();
        keys.sort_by_key(|key| Key::MODIFIERS.iter().position(|modifier| modifier == key));
        let inputs = keys
            .iter()
            .filter_map(|key| {
                let stamp = self.local_stamp();
                self.capture_event(
                    KeyEvent::Release(*key),
                    false,
                    None,
                    LeaderEvidence::PhysicalKeys,
                    stamp,
                )
                .1
            })
            .collect();
        UnseenReleases { keys, inputs }
    }

    pub(crate) fn set_activation_keys(&mut self, keys: ActivationKeys) {
        self.configured = keys;
        self.pending_caps = None;
    }

    /// `modifier` is the Instant Mode key, which `activation` pairs with Push.
    pub(crate) fn set_instant_activation(
        &mut self,
        activation: InstantActivation,
        modifier: InstantModeModifier,
    ) {
        self.instant_activation = activation;
        self.instant_modifier = modifier;
    }

    pub(crate) fn set_caps_activation(&mut self, activation: CapsActivation) {
        self.caps_activation = activation;
        self.pending_caps = None;
    }

    /// A Caps toggle has no held key to match against. Leave the lock change to
    /// its source and remember it only long enough to pair with the next press.
    pub(crate) fn caps_toggled(&mut self, stamp: InputStamp) {
        if self.keys().leader == Some(Key(CapsLock))
            && !self.held.contains_key(&Key(CapsLock))
            && self.caps_activation.mode != CapsActivationMode::Hold
        {
            self.pending_caps = Some(CapsPress {
                stamp,
                prior_lock: None,
            });
        }
    }

    fn keys(&self) -> ActivationKeys {
        self.active.unwrap_or(self.configured)
    }

    pub(crate) fn wants_fallback_space(&self) -> bool {
        self.keys() == ActivationKeys::default() && self.caps_armed
    }

    pub(crate) fn active(&self) -> bool {
        self.active.is_some()
    }

    pub(crate) fn reset(&mut self) {
        self.held.clear();
        self.active = None;
        self.pending_instant = None;
        self.replay_due = false;
        self.caps_armed = false;
        self.pending_caps = None;
        self.inserting = false;
        self.pending_quote_edits = 0;
    }

    /// A listener lost visibility. Ordinary releases can go unseen until it recovers.
    /// A blind Caps press is still paired by its separately registered Carbon hotkey.
    pub(crate) fn interrupt(&mut self, keep_caps: bool) {
        let caps = keep_caps && self.held.contains_key(&Key(CapsLock));
        self.active = None;
        self.pending_instant = None;
        self.replay_due = false;
        self.held.retain(|key, _| caps && *key == Key(CapsLock));
        self.caps_armed &= caps;
        self.pending_caps = None;
        self.inserting = false;
        self.pending_quote_edits = 0;
    }

    pub(crate) fn seed_modifiers(&mut self, modifiers: Vec<Key>) {
        for key in modifiers {
            self.held.entry(key).or_default();
        }
    }

    pub(crate) fn press(&self, key: Key) -> Option<PhysicalPress> {
        self.held.get(&key).copied()
    }

    pub(crate) fn needs_caps_remap(&self) -> bool {
        uses_caps(self.keys())
            || self
                .held
                .get(&Key(CapsLock))
                .is_some_and(|press| press.owner.is_some())
    }

    pub(crate) fn caps_change_deferred(&self) -> bool {
        self.needs_caps_remap() != uses_caps(self.configured)
    }

    /// Called in capture order, under the same lock as the sender. Only the consumer
    /// drains a saturated queue; it also cancels the partial gesture on its thread.
    pub(crate) fn enqueue<T>(&mut self, tx: &SyncSender<T>, event: T) -> bool {
        if !self.overflowed && tx.try_send(event).is_err() {
            log::error!("Keyboard event queue unavailable; cancelling the incomplete gesture");
            self.overflowed = true;
            self.active = None;
            self.pending_instant = None;
            self.caps_armed = false;
            self.pending_caps = None;
            self.inserting = false;
            self.pending_quote_edits = 0;
        }
        !self.overflowed
    }

    pub(crate) fn recover_queue<T>(&mut self, rx: &Receiver<T>) -> bool {
        if !std::mem::take(&mut self.overflowed) {
            return false;
        }
        rx.try_iter().for_each(drop);
        true
    }

    /// An earlier queued edit/exit may finish after the next gesture has started.
    pub(crate) fn processed(&mut self, input: &CapturedKeyEvent, chord: bool, inserting: bool) {
        if self.gesture != input.gesture {
            return;
        }
        if input.may_edit_quote {
            self.pending_quote_edits = self.pending_quote_edits.saturating_sub(1);
            self.inserting = inserting;
        }
        if !chord
            || self
                .active
                .is_some_and(|keys| !self.held.contains_key(&keys.push))
                && self.pending_quote_edits == 0
                && !self.inserting
        {
            self.active = None;
        }
    }

    /// Of the modifiers, only the keys of `modifier` are held: its one side, or for an
    /// either-side key, either side or both.
    fn holds_only(&self, modifier: InstantModeModifier) -> bool {
        Key::MODIFIERS
            .iter()
            .all(|key| modifier.is_key(key) || !self.held.contains_key(key))
            && modifier
                .keys()
                .iter()
                .any(|key| self.held.contains_key(key))
    }

    /// A fresh press of Push with only the Instant Mode key held (see
    /// `InstantActivation`). Push must be a key of its own: not Caps Lock, whose
    /// presses are toggles, and not a side of the modifier itself.
    fn starts_instant(&self, key: Key, keys: ActivationKeys) -> Option<InstantModeModifier> {
        let modifier = self.instant_modifier;
        (self.instant_activation.enabled
            && key == keys.push
            && key != Key(CapsLock)
            && !modifier.is_key(&key)
            && self.holds_only(modifier))
        .then_some(modifier)
    }

    /// Push is held back, waiting for the event that says whether it started a chord.
    /// Returns what to do with `event` when it settles that here; otherwise the event
    /// is captured as usual, with Push given back first if the event decided against
    /// the chord.
    fn settle_pending_instant(
        &mut self,
        modifier: InstantModeModifier,
        keys: ActivationKeys,
        event: &KeyEvent,
        native_repeat: bool,
    ) -> Option<(KeyEventAction, Option<CapturedKeyEvent>)> {
        let (KeyEvent::Press(key) | KeyEvent::Release(key)) = *event;
        match event {
            // Push repeating stays with the gesture.
            KeyEvent::Press(_) if key == keys.push => {
                return Some((KeyEventAction::Consume, None));
            }
            // The Instant Mode key can come up and go down again while Push is held: the
            // next key decides. Held back too, so that the app gets it in order if Push
            // is given back.
            KeyEvent::Press(_) | KeyEvent::Release(_) if modifier.is_key(&key) => {
                match event {
                    KeyEvent::Press(_) => {
                        self.held.insert(key, PhysicalPress::default());
                    }
                    KeyEvent::Release(_) => {
                        self.held.remove(&key);
                    }
                }
                return Some((KeyEventAction::Defer, None));
            }
            // Another key with the modifier held alone: the chord starts with it.
            KeyEvent::Press(_)
                if !native_repeat
                    && !self.held.contains_key(&key)
                    && !Key::MODIFIERS.contains(&key)
                    && key != Key(CapsLock)
                    && self.holds_only(modifier) =>
            {
                self.pending_instant = None;
                self.start_gesture(keys);
                // Push now belongs to the chord, which ends with its release.
                self.held.insert(
                    keys.push,
                    PhysicalPress {
                        owner: Some(self.gesture),
                        activation_role: true,
                    },
                );
                self.held.insert(
                    key,
                    PhysicalPress {
                        owner: Some(self.gesture),
                        activation_role: false,
                    },
                );
                let input = self.captured(
                    KeyEvent::Press(key),
                    keys,
                    None,
                    true,
                    false,
                    Some(modifier),
                );
                return Some((KeyEventAction::Discard, Some(input)));
            }
            // Releasing some other key decides nothing.
            KeyEvent::Release(_) if key != keys.push => return None,
            _ => {}
        }
        // Push came up, or a key went down without the modifier alone: Push was an
        // ordinary shortcut or keystroke, and the rest of it goes to the app too.
        self.pending_instant = None;
        if let Some(push) = self.held.get_mut(&keys.push) {
            push.owner = None;
            push.activation_role = false;
        }
        self.replay_due = true;
        None
    }

    fn start_gesture(&mut self, keys: ActivationKeys) {
        self.active = Some(keys);
        self.gesture = self.gesture.wrapping_add(1);
        self.inserting = false;
        self.pending_quote_edits = 0;
    }

    fn captured(
        &self,
        event: KeyEvent,
        keys: ActivationKeys,
        caps_lock_before_leader: Option<bool>,
        activates: bool,
        may_edit_quote: bool,
        instant: Option<InstantModeModifier>,
    ) -> CapturedKeyEvent {
        CapturedKeyEvent {
            event,
            activation_keys: keys,
            // Allocates only while a modifier is down.
            held_modifiers: Key::MODIFIERS
                .into_iter()
                .filter(|key| self.held.contains_key(key))
                .collect(),
            caps_lock_before_leader,
            activates,
            instant,
            gesture: self.gesture,
            may_edit_quote,
        }
    }

    /// The stamp of an event that carries none of its own.
    fn local_stamp(&self) -> InputStamp {
        let modified = self.pending_caps.is_some()
            && Key::modifiers()
                .iter()
                .any(|key| self.held.contains_key(key));
        InputStamp {
            arrived: Instant::now(),
            event_ns: None,
            source_pid: 0,
            modified,
            modifiers_up: ModifiersUp::UNKNOWN,
        }
    }

    pub(crate) fn capture(
        &mut self,
        event: KeyEvent,
        native_repeat: bool,
        caps_lock_on: Option<bool>,
    ) -> (KeyEventAction, Option<CapturedKeyEvent>) {
        self.capture_with_leader(
            event,
            native_repeat,
            caps_lock_on,
            LeaderEvidence::PhysicalKeys,
        )
    }

    pub(crate) fn capture_with_leader(
        &mut self,
        event: KeyEvent,
        native_repeat: bool,
        caps_lock_on: Option<bool>,
        evidence: LeaderEvidence,
    ) -> (KeyEventAction, Option<CapturedKeyEvent>) {
        let stamp = self.local_stamp();
        self.capture_with_stamp(event, native_repeat, caps_lock_on, evidence, stamp)
    }

    /// The action is the one for the event this call is about: it replays a press held
    /// back earlier when the event, or a release before it, gave that press back.
    pub(crate) fn capture_with_stamp(
        &mut self,
        event: KeyEvent,
        native_repeat: bool,
        caps_lock_on: Option<bool>,
        evidence: LeaderEvidence,
        stamp: InputStamp,
    ) -> (KeyEventAction, Option<CapturedKeyEvent>) {
        let (action, input) =
            self.capture_event(event, native_repeat, caps_lock_on, evidence, stamp);
        if !std::mem::take(&mut self.replay_due) {
            return (action, input);
        }
        let forward = action.forwards();
        (KeyEventAction::Replay { forward }, input)
    }

    fn capture_event(
        &mut self,
        event: KeyEvent,
        native_repeat: bool,
        caps_lock_on: Option<bool>,
        evidence: LeaderEvidence,
        stamp: InputStamp,
    ) -> (KeyEventAction, Option<CapturedKeyEvent>) {
        let keys = self.keys();
        if let Some(modifier) = self.pending_instant {
            if let Some(settled) =
                self.settle_pending_instant(modifier, keys, &event, native_repeat)
            {
                return settled;
            }
        }
        let (KeyEvent::Press(key) | KeyEvent::Release(key)) = event;
        let timed_caps = match event {
            KeyEvent::Press(_) => {
                let pending = self.pending_caps.take();
                if key == Key(CapsLock)
                    && caps_lock_on.is_some()
                    && keys.leader == Some(key)
                    && self.caps_activation.mode == CapsActivationMode::Timed
                    && evidence != LeaderEvidence::BlindCaps
                    && !native_repeat
                    && !self.held.contains_key(&key)
                {
                    self.pending_caps = Some(CapsPress {
                        stamp,
                        prior_lock: caps_lock_on,
                    });
                }
                pending.filter(|caps| {
                    keys.leader == Some(Key(CapsLock))
                        && key == keys.push
                        && !native_repeat
                        && !stamp.modified
                        && !self.held.contains_key(&Key(keycode::KeyMappingCode::Fn))
                        && stamp.follows_within(caps.stamp, self.caps_activation.window_ms)
                })
            }
            KeyEvent::Release(_) => None,
        };
        let was_active = self.active();
        let mut activates = false;
        // The Instant Mode key this press starts a chord with (see `InstantActivation`).
        let mut instant = None;
        let (consume, deliver) = match event {
            KeyEvent::Press(_) => {
                if let Some(&press) = self.held.get(&key) {
                    let owner = press.owner;
                    // Only a repeat of a sequence key already taken by Chord goes
                    // to the controller. A repeat can never start a new gesture.
                    let deliver = owner == Some(self.gesture)
                        && was_active
                        && (self.inserting
                            || self.pending_quote_edits != 0
                            || (key != keys.push && Some(key) != keys.leader))
                        && key != Key(CapsLock);
                    (owner.is_some(), deliver)
                } else if native_repeat {
                    // Capture started midway through this press.
                    (false, false)
                } else {
                    if key == Key(CapsLock) {
                        self.caps_armed = caps_lock_on == Some(false);
                    }
                    activates = !self.overflowed
                        && (key != Key(CapsLock) || caps_lock_on.is_some())
                        && key == keys.push
                        && match keys.leader {
                            None => true,
                            Some(_)
                                if evidence == LeaderEvidence::ControlSpace
                                    && keys == ActivationKeys::default() =>
                            {
                                true
                            }
                            Some(_) if evidence == LeaderEvidence::BlindCaps => false,
                            Some(leader) => {
                                timed_caps.is_some()
                                    || (self.held.contains_key(&leader)
                                        && (leader != Key(CapsLock) || self.caps_armed))
                            }
                        };
                    instant = (!activates && !was_active && !self.overflowed)
                        .then(|| self.starts_instant(key, keys))
                        .flatten();
                    if let Some(modifier) = instant {
                        if self.instant_activation.require_key {
                            self.pending_instant = Some(modifier);
                            self.held.insert(
                                key,
                                PhysicalPress {
                                    owner: Some(self.gesture),
                                    activation_role: true,
                                },
                            );
                            return (KeyEventAction::Defer, None);
                        }
                        activates = true;
                    }
                    let consume = if key == Key(CapsLock) {
                        caps_lock_on.is_some()
                    } else {
                        activates || was_active
                    };
                    if activates {
                        self.start_gesture(keys);
                    }
                    let activation_role =
                        activates || (was_active && !self.inserting && keys.leader == Some(key));
                    self.held.insert(
                        key,
                        PhysicalPress {
                            owner: consume.then_some(self.gesture),
                            activation_role,
                        },
                    );
                    if activates {
                        if let Some(leader) =
                            keys.leader.and_then(|leader| self.held.get_mut(&leader))
                        {
                            leader.activation_role = true;
                        }
                        // A remote Control+Space activation can also have a physical
                        // Control down that reached the focused application.
                        if evidence == LeaderEvidence::ControlSpace
                            && keys == ActivationKeys::default()
                        {
                            use keycode::KeyMappingCode::{ControlLeft, ControlRight};
                            for key in [Key(ControlLeft), Key(ControlRight)] {
                                if let Some(control) = self.held.get_mut(&key) {
                                    control.activation_role = true;
                                }
                            }
                        }
                    }
                    (consume, consume)
                }
            }
            KeyEvent::Release(_) => {
                let down = self.held.remove(&key);
                if key == Key(CapsLock) {
                    self.caps_armed = false;
                }
                if was_active
                    && key == keys.push
                    && self.pending_quote_edits == 0
                    && !self.inserting
                {
                    self.active = None;
                }
                let owner = down.and_then(|press| press.owner);
                let consumed = owner.is_some();
                // Forward the OS release of a leader/modifier held before activation,
                // and tell the controller it is up as well. The chord counts every
                // modifier held when it began, including one an earlier gesture took,
                // so it hears each of their releases.
                (
                    consumed,
                    owner == Some(self.gesture)
                        || (consumed && key == Key(CapsLock))
                        || (was_active
                            && down.is_some_and(|press| press.owner.is_none() || is_modifier(key))),
                )
            }
        };
        // Typing a quote, removing its closing quote, or expanding a macro can
        // enter insert mode. Keep the gesture until the queued edit settles.
        let may_edit_quote = deliver
            && was_active
            && !activates
            && matches!(event, KeyEvent::Press(_))
            && key != keys.push
            && Some(key) != keys.leader
            && (matches!(key.0, Quote | Backspace | Equal | Tab) || key.is_digit());
        if may_edit_quote {
            self.pending_quote_edits += 1;
        }
        let action = if consume {
            KeyEventAction::Consume
        } else {
            KeyEventAction::Forward
        };
        let input = deliver.then(|| {
            self.captured(
                event,
                keys,
                timed_caps.and_then(|caps| caps.prior_lock),
                activates,
                may_edit_quote,
                instant,
            )
        });
        (action, input)
    }
}

pub(crate) fn uses_caps(keys: ActivationKeys) -> bool {
    keys.push == Key(CapsLock) || keys.leader == Some(Key(CapsLock))
}

#[injectable]
pub struct AppKeyboardState {
    #[inject(Mutex::new(PhysicalKeyboard::default()))]
    physical: Mutex<PhysicalKeyboard>,
    observable: KeyboardObservable,
}

impl AppKeyboardState {
    pub(crate) fn physical(&self) -> MutexGuard<'_, PhysicalKeyboard> {
        self.physical.lock()
    }

    pub fn reset(&self) {
        self.physical().reset();
    }

    pub fn is_caps_pressed(&self) -> bool {
        self.physical().held.contains_key(&Key(CapsLock))
    }

    pub fn is_shift_pressed(&self) -> bool {
        let state = self.physical();
        state.held.contains_key(&Key(ShiftLeft)) || state.held.contains_key(&Key(ShiftRight))
    }
}

#[cfg(test)]
mod binding_matrix {
    use crate::models::{ActivationKeys, Key};
    use keycode::KeyMappingCode::{CapsLock, Fn};

    fn assert_native_key_round_trip(key: Key) {
        #[cfg(target_os = "macos")]
        {
            let native = mac_keycode::Key::try_from(key).unwrap();
            assert_eq!(Key::try_from(native).unwrap(), key);
        }
        #[cfg(not(target_os = "macos"))]
        {
            use keycode::{KeyMap, KeyMapping};
            let native = KeyMap::from(key.0);
            assert_ne!(native.evdev, 0, "{key}");
            assert_ne!(native.win, 0, "{key}");
            for mapping in [KeyMapping::Evdev(native.evdev), KeyMapping::Win(native.win)] {
                assert_eq!(
                    KeyMap::from_key_mapping(mapping).unwrap().code,
                    Some(key.0),
                    "{key}"
                );
            }
        }
    }

    #[test]
    fn every_bindable_keyboard_pair_requires_a_fresh_push_while_leader_is_held() {
        use crate::models::{KeyEvent, KeyEventAction, PhysicalKeyboard};
        use keycode::KeyMap;

        // Exercise the physical keyboard page and the separate Apple Fn/Globe key.
        let keys: Vec<Key> = (0..=255)
            .filter_map(|usage| KeyMap::from_usb_code(0x07, usage).ok()?.code)
            .chain([Fn])
            .filter_map(|code| {
                ActivationKeys::parse(None, &code.to_string())
                    .ok()
                    .map(|keys| keys.push)
            })
            .collect();
        assert!(keys.len() > 90);
        for &push in &keys {
            assert_native_key_round_trip(push);
            for leader in std::iter::once(None)
                .chain(keys.iter().copied().filter(|&key| key != push).map(Some))
            {
                let binding = ActivationKeys { leader, push };
                let mut input = PhysicalKeyboard::default();
                input.set_activation_keys(binding);
                let mut send = |event, repeat| {
                    let caps = (event == KeyEvent::Press(Key(CapsLock))).then_some(false);
                    let (action, event) = input.capture(event, repeat, caps);
                    let activated = event.is_some_and(|event| event.activates_chord_mode());
                    (action, activated)
                };
                if let Some(leader) = leader {
                    assert!(!send(KeyEvent::Press(push), false).1, "{binding:?}");
                    assert!(!send(KeyEvent::Press(leader), false).1, "{binding:?}");
                    assert!(!send(KeyEvent::Press(push), true).1, "{binding:?}");
                    assert!(!send(KeyEvent::Release(push), false).1, "{binding:?}");
                    assert!(!send(KeyEvent::Release(leader), false).1, "{binding:?}");
                    assert!(!send(KeyEvent::Press(push), false).1, "{binding:?}");
                    send(KeyEvent::Release(push), false);
                    send(KeyEvent::Press(leader), false);
                }
                assert_eq!(
                    send(KeyEvent::Press(push), false),
                    (KeyEventAction::Consume, true),
                    "{binding:?}"
                );
                if let Some(leader) = leader {
                    assert!(!send(KeyEvent::Release(leader), false).1, "{binding:?}");
                }
                assert_eq!(
                    send(KeyEvent::Press(push), true),
                    (KeyEventAction::Consume, false),
                    "{binding:?}"
                );
                assert_eq!(
                    send(KeyEvent::Release(push), false),
                    (KeyEventAction::Consume, false),
                    "{binding:?}"
                );
                assert!(!input.active(), "{binding:?}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyEventAction::{Consume, Forward};
    use keycode::KeyMappingCode::{self, *};

    fn keys(leader: Option<KeyMappingCode>, push: KeyMappingCode) -> ActivationKeys {
        ActivationKeys {
            leader: leader.map(Key),
            push: Key(push),
        }
    }

    impl PhysicalKeyboard {
        fn down(&mut self, code: KeyMappingCode) -> (KeyEventAction, Option<CapturedKeyEvent>) {
            let lock = (code == CapsLock && self.needs_caps_remap()).then_some(false);
            self.capture(KeyEvent::Press(Key(code)), false, lock)
        }
        fn up(&mut self, code: KeyMappingCode) -> (KeyEventAction, Option<CapturedKeyEvent>) {
            self.capture(KeyEvent::Release(Key(code)), false, None)
        }
        fn repeat(&mut self, code: KeyMappingCode) -> (KeyEventAction, Option<CapturedKeyEvent>) {
            self.capture(KeyEvent::Press(Key(code)), true, None)
        }
    }

    fn stamp(ms: u64, source_pid: i64) -> InputStamp {
        InputStamp {
            arrived: Instant::now(),
            event_ns: Some(ms * 1_000_000),
            source_pid,
            modified: false,
            modifiers_up: ModifiersUp::UNKNOWN,
        }
    }

    /// What an event shows when every modifier but `held` is up.
    fn up_except(held: &[KeyMappingCode]) -> ModifiersUp {
        ModifiersUp::from_keys(
            Key::modifiers()
                .into_iter()
                .filter(|key| !held.contains(&key.0)),
        )
    }

    #[test]
    fn a_modifier_whose_release_never_arrived_is_released_by_the_next_key() {
        // 2026-12-09: Fn went down, its release never reached Chord, and every chord
        // after that read its keys as Fn shortcuts until Chord restarted.
        let mut keyboard = PhysicalKeyboard::default();
        keyboard.down(Fn);
        // macOS sets Fn on function keys such as Caps's F20 even with Fn up, so that
        // press shows every other modifier up but not Fn.
        assert!(
            keyboard
                .release_unseen_modifiers(up_except(&[Fn]), Some(Key(CapsLock)))
                .keys
                .is_empty()
        );
        keyboard.down(CapsLock);
        // Space carries the real state.
        let released = keyboard.release_unseen_modifiers(up_except(&[]), Some(Key(Space)));
        assert_eq!(released.keys, [Key(Fn)]);
        assert!(
            released.inputs.is_empty(),
            "nothing to tell the controller outside a chord"
        );
        let start = keyboard.down(Space).1.unwrap();
        assert!(start.activates_chord_mode());
        assert_eq!(start.held_modifiers, []);
    }

    #[test]
    fn the_chord_hears_a_release_it_missed_before_the_key_that_shows_it() {
        let mut keyboard = PhysicalKeyboard::default();
        keyboard.down(CapsLock);
        assert!(keyboard.down(Space).1.unwrap().activates_chord_mode());
        // Control pressed during the chord, its release lost.
        assert_eq!(keyboard.down(ControlLeft).0, Consume);
        let released = keyboard
            .release_unseen_modifiers(up_except(&[]), Some(Key(KeyF)))
            .inputs;
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].event, KeyEvent::Release(Key(ControlLeft)));
        let typed = keyboard.down(KeyF);
        assert_eq!(typed.0, Consume);
        assert_eq!(typed.1.unwrap().event, KeyEvent::Press(Key(KeyF)));
    }

    #[test]
    fn a_modifier_held_before_the_chord_is_released_to_it_even_if_an_earlier_gesture_took_it() {
        let mut keyboard = PhysicalKeyboard::default();
        keyboard.down(CapsLock);
        assert!(keyboard.down(Space).1.unwrap().activates_chord_mode());
        // Shift goes down during this chord, which takes it.
        assert_eq!(keyboard.down(ShiftLeft).0, Consume);
        keyboard.up(Space);
        // Still down when the next chord starts, which counts it as held.
        let start = keyboard.down(Space).1.unwrap();
        assert!(start.activates_chord_mode());
        assert_eq!(start.held_modifiers, [Key(ShiftLeft)]);
        let release = keyboard.up(ShiftLeft).1;
        assert_eq!(
            release.map(|input| input.event),
            Some(KeyEvent::Release(Key(ShiftLeft)))
        );
    }

    #[test]
    fn an_event_never_releases_its_own_key_or_a_modifier_it_shows_held() {
        let mut keyboard = PhysicalKeyboard::default();
        keyboard.down(ShiftLeft);
        keyboard.down(MetaRight);
        let mut released = |up, key| keyboard.release_unseen_modifiers(up, Some(Key(key))).keys;
        // A Command release: its own event reports it.
        assert_eq!(released(up_except(&[ShiftLeft]), MetaRight), []);
        assert_eq!(released(up_except(&[ShiftLeft, MetaRight]), KeyA), []);
        assert_eq!(released(ModifiersUp::UNKNOWN, KeyA), []);
        assert!(keyboard.held.contains_key(&Key(ShiftLeft)));
        assert!(keyboard.held.contains_key(&Key(MetaRight)));
    }

    fn press_at(
        keyboard: &mut PhysicalKeyboard,
        key: KeyMappingCode,
        at: InputStamp,
    ) -> (KeyEventAction, Option<CapturedKeyEvent>) {
        keyboard.capture_with_stamp(
            KeyEvent::Press(Key(key)),
            false,
            (key == CapsLock).then_some(false),
            LeaderEvidence::PhysicalKeys,
            at,
        )
    }

    #[test]
    fn automatic_accepts_toggle_only_input_and_requires_a_hold_for_physical_caps() {
        let mut keyboard = PhysicalKeyboard::default();
        press_at(&mut keyboard, CapsLock, stamp(10, 0));
        keyboard.up(CapsLock);
        assert_eq!(press_at(&mut keyboard, Space, stamp(20, 0)).0, Forward);
        keyboard.up(Space);

        press_at(&mut keyboard, CapsLock, stamp(25, 0));
        let (action, start) = press_at(&mut keyboard, Space, stamp(2000, 0));
        assert_eq!(action, Consume);
        assert!(start.unwrap().activates_chord_mode());
        keyboard.up(CapsLock);
        keyboard.up(Space);

        keyboard.caps_toggled(stamp(3000, 123));
        let (action, start) = press_at(&mut keyboard, Space, stamp(3750, 123));
        assert_eq!(action, Consume);
        let start = start.unwrap();
        assert!(start.activates_chord_mode());
        assert_eq!(start.caps_lock_before_leader, None);
        assert!(!keyboard.held.contains_key(&Key(CapsLock)));
        assert_eq!(keyboard.up(Space).0, Consume);
        assert!(!keyboard.active());
    }

    #[test]
    fn timed_caps_uses_the_configured_window_and_remembers_the_prior_lock() {
        let mut keyboard = PhysicalKeyboard::default();
        keyboard.set_activation_keys(keys(Some(CapsLock), KeyJ));
        keyboard.set_caps_activation(CapsActivation::new(CapsActivationMode::Timed, 180).unwrap());
        for (push_at, expected) in [(190, true), (191, false)] {
            press_at(&mut keyboard, CapsLock, stamp(10, 0));
            keyboard.up(CapsLock);
            let (action, input) = press_at(&mut keyboard, KeyJ, stamp(push_at, 0));
            assert_eq!(action == Consume, expected);
            if let Some(input) = input {
                assert!(input.activates_chord_mode());
                assert_eq!(input.caps_lock_before_leader, Some(false));
            }
            keyboard.up(KeyJ);
        }
    }

    #[test]
    fn a_timed_toggle_matches_one_fresh_unmodified_push_from_the_same_source() {
        let mut keyboard = PhysicalKeyboard::default();
        for (key, at, repeat) in [
            (Space, stamp(200, 0), false),
            (Space, stamp(851, 123), false),
            (Space, stamp(99, 123), false),
            (
                Space,
                InputStamp {
                    modified: true,
                    ..stamp(200, 123)
                },
                false,
            ),
            (Space, stamp(200, 123), true),
            (KeyA, stamp(200, 123), false),
        ] {
            keyboard.caps_toggled(stamp(100, 123));
            let (action, input) = keyboard.capture_with_stamp(
                KeyEvent::Press(Key(key)),
                repeat,
                None,
                LeaderEvidence::PhysicalKeys,
                at,
            );
            assert_eq!(action, Forward);
            assert!(input.is_none());
            keyboard.up(key);
            assert_eq!(press_at(&mut keyboard, Space, stamp(300, 123)).0, Forward);
            keyboard.up(Space);
        }

        keyboard.set_caps_activation(CapsActivation::new(CapsActivationMode::Hold, 750).unwrap());
        keyboard.caps_toggled(stamp(100, 123));
        assert_eq!(press_at(&mut keyboard, Space, stamp(200, 123)).0, Forward);
    }

    #[test]
    fn remote_control_space_only_activates_the_default_binding_on_a_fresh_press() {
        let mut state = PhysicalKeyboard::default();
        let space = || KeyEvent::Press(Key(Space));
        assert_eq!(state.capture(space(), false, None).0, Forward);
        assert_eq!(
            state
                .capture_with_leader(space(), false, None, LeaderEvidence::ControlSpace)
                .0,
            Forward
        );
        state.up(Space);
        assert_eq!(
            state
                .capture_with_leader(space(), true, None, LeaderEvidence::ControlSpace)
                .0,
            Forward
        );
        assert!(
            state
                .capture_with_leader(space(), false, None, LeaderEvidence::ControlSpace)
                .1
                .unwrap()
                .activates_chord_mode()
        );
        assert!(state.up(Space).1.is_some());

        for binding in [
            keys(Some(ShiftLeft), Space),
            keys(None, F13),
            keys(Some(CapsLock), KeyZ),
        ] {
            state.set_activation_keys(binding);
            assert_eq!(
                state
                    .capture_with_leader(space(), false, None, LeaderEvidence::ControlSpace)
                    .0,
                Forward
            );
            state.up(Space);
        }
        state.set_activation_keys(keys(Some(ControlRight), Space));
        state.down(ControlRight);
        assert!(
            state
                .capture_with_leader(space(), false, None, LeaderEvidence::ControlSpace)
                .1
                .unwrap()
                .activates_chord_mode()
        );
    }

    #[test]
    fn a_blind_caps_push_cannot_rely_on_a_leader_whose_release_may_have_been_missed() {
        let mut state = PhysicalKeyboard::default();
        let caps = || KeyEvent::Press(Key(CapsLock));
        state.set_activation_keys(keys(Some(KeyJ), CapsLock));
        state.down(KeyJ);
        let blind =
            state.capture_with_leader(caps(), false, Some(false), LeaderEvidence::BlindCaps);
        assert!(!blind.1.unwrap().activates_chord_mode());
        state.up(CapsLock);
        state.set_activation_keys(keys(None, CapsLock));
        let blind =
            state.capture_with_leader(caps(), false, Some(false), LeaderEvidence::BlindCaps);
        assert!(blind.1.unwrap().activates_chord_mode());
    }

    #[test]
    fn default_activation_is_frozen_on_down_and_caps_on_only_turns_off() {
        let mut state = PhysicalKeyboard::default();
        state.capture(KeyEvent::Press(Key(CapsLock)), false, Some(true));
        assert!(!state.wants_fallback_space());
        assert_eq!(state.down(Space).0, Forward);
        state.up(Space);
        state.up(CapsLock);

        assert_eq!(state.down(CapsLock).0, Consume);
        assert!(state.wants_fallback_space());
        let captured = state.down(Space).1.unwrap();
        assert_eq!(state.up(CapsLock).0, Consume);
        assert!(captured.activates_chord_mode());
        assert_eq!(captured.activation_keys, ActivationKeys::default());
        assert!(!state.wants_fallback_space());
        assert_eq!(state.down(KeyC).0, Consume);
        assert_eq!(state.up(Space).0, Consume);
        assert_eq!(state.up(KeyC).0, Consume);
        assert_eq!(state.down(KeyD).0, Forward);
    }

    #[test]
    fn push_before_leader_and_repeats_never_reinterpret_the_original_down() {
        for (leader, push) in [(CapsLock, Space), (ShiftRight, KeyJ), (KeyK, AltRight)] {
            let mut state = PhysicalKeyboard::default();
            state.set_activation_keys(keys(Some(leader), push));
            assert_eq!(state.down(push).0, Forward);
            state.down(leader);
            for press in [state.repeat(push), state.down(push)] {
                assert_eq!(press.0, Forward);
                assert!(press.1.is_none());
            }
            assert_eq!(state.up(push).0, Forward);
            assert!(state.down(push).1.unwrap().activates_chord_mode());
            let repeated = state.repeat(push);
            assert_eq!(repeated.0, Consume);
            assert!(repeated.1.is_none());
        }
    }

    #[test]
    fn side_specific_modifiers_and_forwarded_releases_follow_the_physical_down() {
        let mut state = PhysicalKeyboard::default();
        let binding = keys(Some(ControlRight), ShiftLeft);
        state.set_activation_keys(binding);
        state.down(ControlLeft);
        assert_eq!(state.down(ShiftLeft).0, Forward);
        state.up(ShiftLeft);
        state.down(ControlRight);
        assert_eq!(state.down(ShiftRight).0, Forward);
        let activation = state.down(ShiftLeft).1.unwrap();
        assert!(activation.activates_chord_mode());
        for key in [ControlLeft, ControlRight, ShiftLeft, ShiftRight] {
            assert!(activation.held_modifiers.contains(&Key(key)));
        }
        for key in [ShiftRight, ControlRight, ControlLeft] {
            let release = state.up(key);
            assert_eq!(release.0, Forward);
            assert_eq!(release.1.unwrap().activation_keys, binding);
        }
        assert_eq!(state.up(ShiftLeft).0, Consume);
    }

    #[test]
    fn rebind_during_hold_keeps_the_original_push_and_next_gesture_uses_new_keys() {
        let mut state = PhysicalKeyboard::default();
        let first = keys(Some(KeyD), KeyF);
        let next = keys(None, F13);
        state.set_activation_keys(first);
        assert_eq!(state.down(KeyD).0, Forward);
        let activation = state.down(KeyF).1.unwrap();
        state.set_activation_keys(next);
        let ordinary = state.down(F13).1.unwrap();
        assert_eq!(ordinary.activation_keys, first);
        assert!(!ordinary.activates_chord_mode());
        state.up(F13);
        assert_eq!(state.up(KeyD).0, Forward);
        let first_release = state.up(KeyF).1.unwrap();
        assert_eq!(first_release.activation_keys, first);
        let second = state.down(F13).1.unwrap();
        assert_eq!(second.activation_keys, next);
        assert!(second.activates_chord_mode());
        state.processed(&first_release, false, false);
        assert!(state.active());
        assert_ne!(activation.gesture, second.gesture);
    }

    #[test]
    fn leaderless_push_requires_a_fresh_down_after_ownership_reset() {
        for push in [F13, KeyZ, ControlLeft, Space, CapsLock] {
            let mut state = PhysicalKeyboard::default();
            state.set_activation_keys(keys(None, push));
            for _ in 0..2 {
                state.reset();
                assert_eq!(state.repeat(push).0, Forward);
                assert_eq!(state.up(push).0, Forward);
                assert!(state.down(push).1.unwrap().activates_chord_mode());
                assert!(state.repeat(push).1.is_none());
                assert_eq!(state.up(push).0, Consume);
            }
        }
    }

    #[test]
    fn caps_mapping_and_fallback_follow_current_gesture_until_release() {
        let mut state = PhysicalKeyboard::default();
        let f13 = keys(None, F13);
        assert!(state.needs_caps_remap());
        state.down(CapsLock);
        state.down(Space);
        state.set_activation_keys(f13);
        assert!(state.needs_caps_remap());
        assert!(state.caps_change_deferred());
        state.up(Space);
        assert!(!state.wants_fallback_space());
        assert!(state.needs_caps_remap(), "wait for the remapped Caps up");
        state.up(CapsLock);
        assert!(!state.needs_caps_remap());
        assert!(!state.caps_change_deferred());
        assert_eq!(state.down(CapsLock).0, Forward);
        assert_eq!(state.down(Space).0, Forward);
        state.up(CapsLock);
        state.up(Space);

        state.down(F13);
        state.set_activation_keys(keys(Some(KeyJ), CapsLock));
        assert!(!state.needs_caps_remap());
        state.up(F13);
        assert!(state.needs_caps_remap());
    }

    #[test]
    fn quote_edits_pin_the_binding_across_push_up_until_controller_decides() {
        for edit in [Quote, Backspace, Equal, Tab, Digit2] {
            let mut state = PhysicalKeyboard::default();
            let original = keys(None, F13);
            state.set_activation_keys(original);
            state.down(F13);
            let opening = state.down(edit).1.unwrap();
            state.up(F13);
            state.set_activation_keys(keys(None, F14));
            state.processed(&opening, true, true);
            assert!(state.active());
            assert!(!state.down(F14).1.unwrap().activates_chord_mode());
            assert_eq!(state.down(F13).1.unwrap().activation_keys, original);
            state.up(F13);
            assert!(!state.active());
        }
    }

    #[test]
    fn queue_overflow_cancels_the_partial_gesture_without_losing_key_up_pairing() {
        let mut state = PhysicalKeyboard::default();
        state.set_activation_keys(keys(None, F13));
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let pending = state.down(F13).1.unwrap();
        state.enqueue(&tx, pending);
        let extra = state.down(KeyJ).1.unwrap();
        state.enqueue(&tx, extra);
        assert!(!state.active());
        assert!(state.recover_queue(&rx));
        assert!(rx.try_recv().is_err());
        assert_eq!(state.repeat(F13).0, Consume);
        assert_eq!(state.up(F13).0, Consume);
        assert_eq!(state.up(KeyJ).0, Consume);
        assert!(state.down(F13).1.unwrap().activates_chord_mode());
    }

    /// The action for an event the controller never hears about.
    fn unheard((action, input): (KeyEventAction, Option<CapturedKeyEvent>)) -> KeyEventAction {
        assert!(input.is_none(), "the controller heard {input:?}");
        action
    }

    fn instant(require_key: bool, modifier: InstantModeModifier) -> PhysicalKeyboard {
        let mut state = PhysicalKeyboard::default();
        state.set_instant_activation(
            InstantActivation {
                enabled: true,
                require_key,
            },
            modifier,
        );
        state
    }

    #[test]
    fn command_space_alone_is_held_back_and_given_back_when_space_comes_up() {
        let mut state = instant(true, InstantModeModifier::Meta);
        assert_eq!(unheard(state.down(MetaLeft)), Forward);
        assert_eq!(unheard(state.down(Space)), KeyEventAction::Defer);
        assert_eq!(unheard(state.repeat(Space)), Consume);
        // Spotlight gets Command+Space as Space comes up.
        assert_eq!(
            unheard(state.up(Space)),
            KeyEventAction::Replay { forward: true }
        );
        assert!(!state.active());
        assert_eq!(unheard(state.up(MetaLeft)), Forward);
        assert_eq!(unheard(state.down(KeyA)), Forward);
    }

    #[test]
    fn lifting_the_modifier_with_space_down_decides_nothing_until_the_next_key() {
        // "I a": Shift comes up before Space, then Space: a typed space.
        let mut state = instant(true, InstantModeModifier::Shift);
        state.down(ShiftLeft);
        assert_eq!(unheard(state.down(Space)), KeyEventAction::Defer);
        assert_eq!(unheard(state.up(ShiftLeft)), KeyEventAction::Defer);
        assert_eq!(
            unheard(state.up(Space)),
            KeyEventAction::Replay { forward: true }
        );
        assert_eq!(unheard(state.down(KeyA)), Forward);
        state.up(KeyA);
        // Rolled over: `a` goes down before Space comes up, without Shift.
        state.down(ShiftLeft);
        assert_eq!(unheard(state.down(Space)), KeyEventAction::Defer);
        assert_eq!(unheard(state.up(ShiftLeft)), KeyEventAction::Defer);
        assert_eq!(
            unheard(state.down(KeyA)),
            KeyEventAction::Replay { forward: true }
        );
        assert_eq!(unheard(state.up(Space)), Forward);
        assert!(!state.active());
    }

    #[test]
    fn only_right_command_starts_a_chord_when_it_is_the_instant_mode_key() {
        let mut state = instant(false, InstantModeModifier::MetaRight);
        // Left Command+Space is Spotlight's, untouched.
        assert_eq!(unheard(state.down(MetaLeft)), Forward);
        assert_eq!(unheard(state.down(Space)), Forward);
        assert_eq!(unheard(state.up(Space)), Forward);
        // So is Space with both sides down: Left Command makes it another combination.
        state.down(MetaRight);
        assert_eq!(unheard(state.down(Space)), Forward);
        state.up(Space);
        state.up(MetaLeft);
        let (_, start) = state.down(Space);
        let start = start.unwrap();
        assert!(start.activates_chord_mode());
        assert_eq!(start.instant, Some(InstantModeModifier::MetaRight));
    }

    #[test]
    fn a_key_with_command_held_starts_the_chord_and_space_ends_it() {
        let mut state = instant(true, InstantModeModifier::Meta);
        state.down(MetaRight);
        assert_eq!(unheard(state.down(Space)), KeyEventAction::Defer);
        let (action, start) = state.down(Minus);
        assert_eq!(action, KeyEventAction::Discard);
        let start = start.unwrap();
        assert!(start.activates_chord_mode());
        assert_eq!(start.event, KeyEvent::Press(Key(Minus)));
        assert_eq!(start.instant, Some(InstantModeModifier::Meta));
        assert_eq!(start.held_modifiers, [Key(MetaRight)]);
        state.processed(&start, true, false);
        assert_eq!(state.up(Minus).0, Consume);
        assert_eq!(state.down(KeyA).0, Consume);
        state.up(KeyA);
        // Lifting Command only stops running keys at once; the chord goes on.
        let (action, lifted) = state.up(MetaRight);
        assert_eq!(action, Forward);
        state.processed(&lifted.unwrap(), true, false);
        assert!(state.active());
        assert_eq!(state.down(KeyW).0, Consume);
        state.up(KeyW);
        assert_eq!(state.repeat(Space).0, Consume);
        let (action, end) = state.up(Space);
        assert_eq!(action, Consume);
        assert_eq!(end.unwrap().instant, None);
        assert!(!state.active());
        assert_eq!(unheard(state.down(KeyA)), Forward);
    }

    #[test]
    fn the_modifier_can_be_lifted_and_pressed_again_before_the_key() {
        let mut state = instant(true, InstantModeModifier::Meta);
        state.down(MetaLeft);
        state.down(Space);
        assert_eq!(unheard(state.up(MetaLeft)), KeyEventAction::Defer);
        assert_eq!(unheard(state.down(MetaRight)), KeyEventAction::Defer);
        let start = state.down(Slash).1.unwrap();
        assert!(start.activates_chord_mode());
        assert_eq!(start.held_modifiers, [Key(MetaRight)]);
    }

    #[test]
    fn another_modifier_or_a_repeat_gives_the_gesture_back() {
        let mut state = instant(true, InstantModeModifier::Shift);
        state.down(ShiftLeft);
        assert_eq!(unheard(state.down(Space)), KeyEventAction::Defer);
        assert_eq!(
            unheard(state.down(ControlLeft)),
            KeyEventAction::Replay { forward: true }
        );
        assert_eq!(unheard(state.repeat(Space)), Forward);
        assert_eq!(unheard(state.up(Space)), Forward);
        state.up(ControlLeft);
        state.up(ShiftLeft);
        // A repeat of a key held from before decides against the chord as well.
        state.down(ShiftLeft);
        state.down(KeyI);
        assert_eq!(unheard(state.down(Space)), KeyEventAction::Defer);
        assert_eq!(
            unheard(state.repeat(KeyI)),
            KeyEventAction::Replay { forward: true }
        );
        assert!(!state.active());
    }

    #[test]
    fn without_waiting_for_a_key_push_starts_the_chord_and_ends_it() {
        let mut state = instant(false, InstantModeModifier::Meta);
        state.down(MetaLeft);
        let (action, start) = state.down(Space);
        assert_eq!(action, Consume);
        let start = start.unwrap();
        assert!(start.activates_chord_mode());
        assert_eq!(start.instant, Some(InstantModeModifier::Meta));
        state.processed(&start, true, false);
        let (_, lifted) = state.up(MetaLeft);
        state.processed(&lifted.unwrap(), true, false);
        assert!(state.active());
        assert_eq!(state.down(Minus).0, Consume);
        state.up(Minus);
        state.up(Space);
        assert!(!state.active());
    }

    #[test]
    fn instant_starts_need_the_setting_and_the_modifier_alone() {
        let mut state = PhysicalKeyboard::default();
        state.down(MetaLeft);
        assert_eq!(unheard(state.down(Space)), Forward);
        let mut state = instant(true, InstantModeModifier::Meta);
        state.down(MetaLeft);
        state.down(ShiftLeft);
        assert_eq!(unheard(state.down(Space)), Forward);
        let mut state = instant(true, InstantModeModifier::Meta);
        state.down(ShiftLeft);
        assert_eq!(unheard(state.down(Space)), Forward);
        // Caps+Space with Command held is still an ordinary start.
        let mut state = instant(true, InstantModeModifier::Meta);
        state.down(MetaLeft);
        state.down(CapsLock);
        let start = state.down(Space).1.unwrap();
        assert!(start.activates_chord_mode());
        assert_eq!(start.instant, None);
    }

    #[test]
    fn a_lost_modifier_release_still_needs_the_next_key_to_decide() {
        let mut state = instant(true, InstantModeModifier::Meta);
        state.down(MetaLeft);
        assert_eq!(unheard(state.down(Space)), KeyEventAction::Defer);
        // Command's release never arrived; the next key shows it up, without Command.
        let released = state.release_unseen_modifiers(up_except(&[]), Some(Key(KeyA)));
        assert_eq!(released.keys, [Key(MetaLeft)]);
        assert_eq!(
            unheard(state.down(KeyA)),
            KeyEventAction::Replay { forward: true }
        );
        assert_eq!(unheard(state.up(Space)), Forward);
    }
}
