use crate::app::AppHandleExt;
use crate::models::{ActivationKeys, CapturedKeyEvent, InstantModeModifier, Key, KeyEvent};
use crate::state::{AppModeObservable, AppModeState, Observable};
use anyhow::Result;
use atomic_enum::atomic_enum;
use derive_more::Display;
use nject::{inject, injectable};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager};

#[atomic_enum(AtomicAppModeState)]
#[derive(PartialEq, Display)]
pub enum AppMode {
    Idle,
    Chord,
}

impl AppMode {
    pub fn is_idle(&self) -> bool {
        self == &AppMode::Idle
    }

    pub fn is_chord(&self) -> bool {
        self == &AppMode::Chord
    }
}

#[injectable]
pub struct AppController {
    #[inject(AtomicAppModeState::new(AppMode::Idle))]
    mode: AtomicAppModeState,

    handle: AppHandle,
    observable: AppModeObservable,
}

impl AppController {
    pub fn app_mode(&self) -> AppMode {
        self.mode.load(Ordering::SeqCst)
    }

    pub fn handle_key_event(&self, input: &CapturedKeyEvent) -> Result<()> {
        let key_event = &input.event;
        let app_mode = self.app_mode();
        log::debug!("handling key event in {app_mode} mode");

        match app_mode {
            AppMode::Chord => {
                let chord_mode_manager = self.handle.app_state().chord_mode_manager();
                let activation = chord_mode_manager.activation_keys();
                // Each key is read with the modifiers that are down, never with one
                // whose release the chord did not see.
                chord_mode_manager.follow_held_modifiers(input);
                if chord_mode_manager.is_inserting() {
                    if input.activation_keys == activation && input.activates_chord_mode() {
                        chord_mode_manager.finish_insert(&input.held_modifiers)?;
                        self.handle.app_state().keyboard().on_normal_mode_started(
                            input.activation_keys,
                            input.caps_lock_before_leader,
                        );
                    } else if chord_mode_manager.handle_insert_key_event(key_event)? {
                        self.set_idle_mode()?;
                    }
                } else {
                    let handled = chord_mode_manager.handle_key_event(key_event);
                    // Releasing the key the chord lasts for ends capture even when a
                    // handler or the panel fails: Push, or for a chord started in
                    // Instant Mode, the last side of its modifier that was down.
                    let ends = match input.instant {
                        Some(modifier) => {
                            matches!(key_event, KeyEvent::Release(key) if modifier.is_key(key))
                                && !input.held_modifiers.iter().any(|key| modifier.is_key(key))
                        }
                        None => *key_event == KeyEvent::Release(activation.push),
                    };
                    if ends {
                        self.set_idle_mode()?;
                    }
                    handled?;
                }
            }
            AppMode::Idle => {
                if input.activates_chord_mode() {
                    self.set_chord_mode(
                        input.activation_keys,
                        &input.held_modifiers,
                        input.instant,
                    )?;
                    if input.instant.is_none() {
                        self.handle.app_state().keyboard().on_normal_mode_started(
                            input.activation_keys,
                            input.caps_lock_before_leader,
                        );
                    } else if *key_event != KeyEvent::Press(input.activation_keys.push) {
                        // The key that confirmed an Instant Mode start is the chord's first.
                        self.handle
                            .app_state()
                            .chord_mode_manager()
                            .handle_key_event(key_event)?;
                    }
                }
            }
        }

        Ok(())
    }

    pub fn set_idle_mode(&self) -> Result<()> {
        self.mode.store(AppMode::Idle, Ordering::SeqCst);
        // First, and whatever fails below: the keyboard and Caps Lock go back to how
        // they were. Hiding the panel can take a while, and what is typed meanwhile
        // is no longer Chord's.
        self.handle.app_state().keyboard().on_chord_mode_ended();
        let published = self.observable.set_state(|_| AppModeState::Idle);
        let chord_mode_manager = self.handle.app_state().chord_mode_manager();
        chord_mode_manager.ensure_inactive()?;
        published
    }

    /// Enters chord mode. Nothing here may keep it from starting: with no focused window,
    /// a display change or a panel that fails to draw, the activation gesture still starts a chord.
    fn set_chord_mode(
        &self,
        activation: ActivationKeys,
        held_modifiers: &[Key],
        instant: Option<InstantModeModifier>,
    ) -> Result<()> {
        let state = self.handle.app_state();
        if let Err(error) = state.frontmost().refresh_chord_context() {
            log::warn!("Starting the chord without refreshing its context: {error:#}");
        }
        self.mode.store(AppMode::Chord, Ordering::SeqCst);
        if let Err(error) = self.observable.set_state(|_| AppModeState::Chord) {
            log::error!("Failed to publish chord mode: {error:#}");
        }
        // Package workers exit while unused; this starts them while the chord is typed.
        state
            .chord_package_manager()
            .start_workers_for_frontmost_app();
        if let Err(error) =
            state
                .chord_mode_manager()
                .ensure_active(activation, held_modifiers, instant)
        {
            log::error!("Failed to show chord mode: {error:#}");
        }
        Ok(())
    }
}
