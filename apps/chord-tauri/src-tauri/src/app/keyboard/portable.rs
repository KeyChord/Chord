use super::caps_lock_guard::CapsLockGuard;
use super::health::{Backoff, InputHealth};
use crate::app::AppHandleExt;
use crate::desktop_platform as platform;
use crate::models::{
    ActivationKeys, AppKeyboardState, CapsActivation, CapturedKeyEvent, Key, KeyEvent,
    KeyEventAction,
};
use anyhow::Result;
use keycode::KeyMappingCode::CapsLock;
use nject::injectable;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::{Duration, Instant};
use tauri::AppHandle;

const SUPERVISOR_INTERVAL: Duration = Duration::from_millis(250);

#[injectable]
pub struct AppKeyboard {
    keyboard_state: AppKeyboardState,
    handle: AppHandle,
    #[inject(InputHealth::default())]
    health: InputHealth,
    #[inject(CapsLockGuard::default())]
    caps: CapsLockGuard,
}

impl AppKeyboard {
    pub fn state(&self) -> &AppKeyboardState {
        &self.keyboard_state
    }

    pub fn set_caps_activation(&self, activation: CapsActivation) {
        self.keyboard_state
            .physical()
            .set_caps_activation(activation);
    }

    /// The key that, pressed with Leader or during a chord, runs keys at once (see
    /// `InstantModeModifier`).
    pub fn set_instant_mode_modifier(&self, modifier: crate::models::InstantModeModifier) {
        self.keyboard_state
            .physical()
            .set_instant_mode_modifier(modifier);
    }

    pub fn set_activation_keys(&self, keys: ActivationKeys) {
        self.keyboard_state.physical().set_activation_keys(keys);
    }

    pub fn input_handlers_running(&self) -> bool {
        self.health.tap_running()
    }

    pub fn reset_input_state(&self) {
        self.on_chord_mode_ended();
        let mut physical = self.keyboard_state.physical();
        physical.reset();
        // evdev grabs idle devices. A modifier held before the grab can be
        // released outside our stream and must not be remembered as a Leader.
        #[cfg(windows)]
        physical.seed_modifiers(Self::held_modifier_keys());
    }

    pub fn set_input_owner(&self, _active: bool) {}

    pub fn release_input(&self) {
        self.reset_input_state();
    }

    pub fn on_normal_mode_started(&self, keys: ActivationKeys, before_timed_press: Option<bool>) {
        if !crate::models::uses_caps(keys) {
            return;
        }
        self.caps
            .normal_mode_started(Self::get_caps_lock().unwrap_or(false), before_timed_press);
        Self::apply_caps(false);
    }

    pub fn on_chord_mode_ended(&self) {
        if let Some(enabled) = self.caps.chord_ended() {
            Self::apply_caps(enabled);
        }
    }

    pub fn held_modifier_keys() -> Vec<Key> {
        platform::held_modifier_keys()
    }

    pub fn get_caps_lock() -> Result<bool> {
        platform::caps_lock()
    }

    fn apply_caps(enabled: bool) {
        if let Err(error) = platform::set_caps_lock(enabled) {
            log::warn!("Could not change Caps Lock: {error:#}");
        }
    }

    pub(super) fn start_supervisor(&self) -> Result<()> {
        let (send, receive) = sync_channel::<(u64, Option<CapturedKeyEvent>)>(1024);
        let handle = self.handle.clone();
        std::thread::Builder::new()
            .name("chord-key-events".into())
            .spawn(move || {
                while let Ok((generation, event)) = receive.recv() {
                    let state = handle.app_state();
                    if state.keyboard().state().physical().recover_queue(&receive) {
                        state
                            .dev_lockfile_detector()
                            .with_input_generation(generation, || {
                                let _ = state.app_controller().set_idle_mode();
                            });
                        continue;
                    }
                    state
                        .dev_lockfile_detector()
                        .with_input_generation(generation, || {
                            let Some(event) = event else {
                                // A listener lost its device. Cancel in queue order
                                // without synthesizing a Push-up that would run input.
                                if let Err(error) = state.app_controller().set_idle_mode() {
                                    log::error!(
                                        "Failed to cancel interrupted keyboard input: {error:#}"
                                    );
                                }
                                return;
                            };
                            if event.activates_chord_mode() {
                                state.frontmost().capture_current();
                            }
                            state.keyboard().handle_caps(&event.event);
                            if let Err(error) = state.app_controller().handle_key_event(&event) {
                                log::error!("Failed to handle key event: {error:#}");
                            }
                            let chord = state.app_controller().app_mode().is_chord();
                            let inserting = event.may_edit_quote
                                && chord
                                && state.chord_mode_manager().input_manager.is_inserting();
                            state
                                .keyboard()
                                .state()
                                .physical()
                                .processed(&event, chord, inserting);
                        });
                }
            })?;
        let handle = self.handle.clone();
        std::thread::Builder::new()
            .name("chord-input".into())
            .spawn(move || {
                let mut backoff = Backoff::default();
                let stop = AtomicBool::new(false);
                loop {
                    let state = handle.app_state();
                    let keyboard = state.keyboard();
                    if state
                        .permissions()
                        .refresh_if_changed()
                        .is_ok_and(|p| p.accessibility)
                        && backoff.ready(Instant::now())
                    {
                        let filter_handle = handle.clone();
                        let filter_send = send.clone();
                        let ready_handle = handle.clone();
                        let ready = move || {
                            ready_handle
                                .app_state()
                                .keyboard()
                                .health
                                .set_tap_running(true)
                        };
                        let owner_handle = handle.clone();
                        let result = platform::listen(
                            &stop,
                            Box::new(move |event, repeat| {
                                filter_handle.app_state().keyboard().filter(
                                    &filter_send,
                                    event,
                                    repeat,
                                )
                            }),
                            Box::new(ready),
                            move || {
                                owner_handle
                                    .app_state()
                                    .dev_lockfile_detector()
                                    .with_input_owner(|_| ())
                                    .is_some()
                            },
                        );
                        keyboard.health.set_tap_running(false);
                        keyboard.keyboard_state.physical().reset();
                        let owner = state
                            .dev_lockfile_detector()
                            .with_current_input_owner(|generation| generation);
                        if let Some(generation) = owner {
                            // Only the supervisor sends here. The native listener
                            // has stopped and the ownership gate is no longer held.
                            if send.send((generation, None)).is_err() {
                                log::error!("Keyboard event handler stopped");
                                return;
                            }
                        }
                        let delay = backoff.failed(Instant::now());
                        if let Err(error) = result {
                            log::warn!(
                                "Keyboard listener stopped (retrying in {delay:?}): {error:#}"
                            );
                        }
                    }
                    std::thread::sleep(SUPERVISOR_INTERVAL);
                }
            })?;
        Ok(())
    }

    fn filter(
        &self,
        send: &SyncSender<(u64, Option<CapturedKeyEvent>)>,
        event: KeyEvent,
        repeat: bool,
    ) -> bool {
        self.handle
            .app_state()
            .dev_lockfile_detector()
            .with_input_owner(|generation| {
                let mut physical = self.keyboard_state.physical();
                let caps_lock_on = (event == KeyEvent::Press(Key(CapsLock))
                    && !repeat
                    && physical.needs_caps_remap())
                .then(|| Self::get_caps_lock().unwrap_or(false));
                let (action, input) = physical.capture(event, repeat, caps_lock_on);
                if let Some(input) = input {
                    physical.enqueue(send, (generation, Some(input)));
                }
                action == KeyEventAction::Consume
            })
            .unwrap_or(false)
    }

    fn handle_caps(&self, event: &KeyEvent) {
        let enabled = match event {
            KeyEvent::Press(Key(CapsLock)) => {
                let state = self.handle.app_state();
                let normal = state.app_controller().app_mode().is_chord()
                    && !state.chord_mode_manager().input_manager.is_inserting();
                self.caps
                    .pressed(Self::get_caps_lock().unwrap_or(false), normal)
            }
            KeyEvent::Release(Key(CapsLock)) => self.caps.released(),
            _ => None,
        };
        if let Some(enabled) = enabled {
            Self::apply_caps(enabled);
        }
    }
}
