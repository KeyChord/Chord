use crate::app::chord_runner::ChordActionTask;
#[cfg(target_os = "macos")]
use crate::app::chord_runner::media_key::{self, MediaKey};
use crate::models::{ShortcutChordAction, SimulatedShortcutAction};
use anyhow::{Context, Result, anyhow};
use nject::injectable;
#[cfg(target_os = "macos")]
use objc2_app_kit::NSEventModifierFlags;
use tauri::AppHandle;
use tauri::async_runtime::JoinHandle;

#[injectable]
#[derive(Clone)]
pub struct ShortcutChordActionTaskRunner {
    handle: AppHandle,
}

#[cfg(target_os = "macos")]
#[derive(Clone, Copy, PartialEq)]
enum ShortcutStep {
    Key(rdev::Key, bool),
    Media(MediaKey, NSEventModifierFlags, bool),
}

/// The steps with whether each presses or releases.
#[cfg(target_os = "macos")]
fn macos_shortcut_steps(
    actions: Vec<SimulatedShortcutAction>,
) -> Result<Vec<(ShortcutStep, bool)>> {
    let mut steps = Vec::with_capacity(actions.len());
    // Quartz may process the posted modifier events after we construct the media event.
    let mut held = Vec::new();
    for action in actions {
        let (key, pressed, suppress_shift) = match action {
            SimulatedShortcutAction::Press(key, suppress_shift) => (key, true, suppress_shift),
            SimulatedShortcutAction::Release(key, suppress_shift) => (key, false, suppress_shift),
        };
        if let Some(media) = MediaKey::from_code(key.0) {
            // A media press posts both edges together.
            if pressed {
                let flags = held
                    .iter()
                    .fold(NSEventModifierFlags::empty(), |flags, (_, flag)| {
                        flags | *flag
                    });
                steps.push((ShortcutStep::Media(media, flags, suppress_shift), true));
            }
            continue;
        }
        if let Some(flag) = media_key::modifier_flag(key.0) {
            held.retain(|(code, _)| *code != key.0);
            if pressed {
                held.push((key.0, flag));
            }
        }
        steps.push((ShortcutStep::Key(key.try_into()?, suppress_shift), pressed));
    }
    Ok(steps)
}

/// Injects the steps in order. After a failure nothing more is pressed, but every key that
/// is down still comes up: the releases that follow run, and so do releases for the keys
/// pressed here. Returns the first error.
fn inject_steps<K: Copy + PartialEq>(
    steps: impl IntoIterator<Item = (K, bool)>,
    mut inject: impl FnMut(K, bool) -> Result<()>,
) -> Result<()> {
    let mut result: Result<()> = Ok(());
    let mut pressed: Vec<K> = Vec::new();
    for (key, down) in steps {
        if !down {
            pressed.retain(|held| *held != key);
            result = result.and(inject(key, false));
        } else if result.is_ok() {
            result = inject(key, true);
            if result.is_ok() {
                pressed.push(key);
            }
        } else {
            break;
        }
    }
    if result.is_err() {
        for key in pressed.into_iter().rev() {
            let _ = inject(key, false);
        }
    }
    result
}

/// Windows and X11 apply the keyboard's logical modifier state to injected keys.
#[cfg(any(not(target_os = "macos"), test))]
pub(crate) fn simulate_with_modifiers(
    actions: &[SimulatedShortcutAction],
    held: &[crate::models::Key],
    physical: impl Fn(crate::models::Key) -> Option<crate::models::PhysicalPress>,
    mut inject: impl FnMut(crate::models::Key, bool) -> Result<()>,
) -> Result<()> {
    use SimulatedShortcutAction::{Press, Release};
    use keycode::KeyMappingCode::{ShiftLeft, ShiftRight};
    let suppress_shift = actions
        .iter()
        .any(|action| matches!(action, Press(_, true) | Release(_, true)));
    let mut released = Vec::new();
    let suppressed = (|| -> Result<()> {
        for &key in held {
            let press = physical(key);
            // A swallowed physical Push has no down to restore in the target application.
            if press.is_some_and(|press| !press.forwarded()) {
                continue;
            }
            if press.is_some_and(|press| press.activation_role)
                || (suppress_shift && matches!(key.0, ShiftLeft | ShiftRight))
            {
                inject(key, false)?;
                released.push((key, press.is_some()));
            }
        }
        Ok(())
    })();
    let steps = actions
        .iter()
        .map(|action| match *action {
            Press(key, _) => (key, true),
            Release(key, _) => (key, false),
        })
        .take_while(|(_, down)| suppressed.is_ok() || !down);
    let injected = inject_steps(steps, |key, down| {
        // An explicit release must not lift a modifier still held by the user.
        // Temporarily suppressed keys get their physical state back below.
        if !down
            && held.contains(&key)
            && !released.iter().any(|(released, _)| *released == key)
            && physical(key).is_some_and(|press| press.forwarded())
        {
            return Ok(());
        }
        inject(key, down)
    });
    let mut result = suppressed.and(injected);
    for (key, tracked) in released {
        let physically_down = || !tracked || physical(key).is_some_and(|press| press.forwarded());
        if physically_down() {
            // Physical input can arrive during injection. Avoid a stuck modifier if
            // the real up won the race against our restoring down.
            let restored = inject(key, true).and_then(|()| {
                if physically_down() {
                    Ok(())
                } else {
                    inject(key, false)
                }
            });
            result = result.and(restored);
        }
    }
    result
}

impl ShortcutChordActionTaskRunner {
    // We use `rdev` for simulate instead of Enigo because rdev sends actual keypresses
    // instead of enigo's input injection (this works better in some apps, e.g. cmd+1 in IntelliJ)
    #[cfg(target_os = "macos")]
    pub fn simulate_shortcut_actions(&self, actions: Vec<SimulatedShortcutAction>) -> Result<()> {
        use crate::app::AppHandleExt;
        let steps = macos_shortcut_steps(actions)?;
        let state = self.handle.app_state();
        let instant_key = if state.app_controller().app_mode().is_chord() {
            state.chord_mode_manager().instant_mode_modifier()
        } else {
            state.settings().instant_mode_modifier()
        };
        let handle = self.handle.clone();

        // rdev must be run on the main thread. Wait for the closure so failures can
        // propagate to the task runner and trigger user feedback.
        let (result_tx, result_rx) = std::sync::mpsc::sync_channel(1);
        self.handle.run_on_main_thread(move || {
            let result = inject_steps(steps, |step, down| match step {
                ShortcutStep::Key(key, suppress_shift) => {
                    let event = if down {
                        rdev::EventType::KeyPress(key)
                    } else {
                        rdev::EventType::KeyRelease(key)
                    };
                    rdev::simulate(&event, suppress_shift)
                        .map_err(|e| anyhow!("error simulating keypress: {e}"))
                }
                ShortcutStep::Media(..) if !down => Ok(()),
                ShortcutStep::Media(key, flags, suppress_shift) => media_key::press(
                    key,
                    flags,
                    suppress_shift,
                    handle.app_state().keyboard().state(),
                    instant_key,
                )
                .map_err(|e| anyhow!("error pressing media key {key:?}: {e:#}")),
            });
            let _ = result_tx.send(result);
        })?;

        result_rx
            .recv()
            .context("main thread stopped before simulating shortcut")?
    }

    #[cfg(not(target_os = "macos"))]
    pub fn simulate_shortcut_actions(&self, actions: Vec<SimulatedShortcutAction>) -> Result<()> {
        use crate::app::AppHandleExt;
        crate::desktop_platform::simulate_keys(&actions, self.handle.app_state().keyboard().state())
    }

    pub fn get_start_simulated_shortcut_actions(
        &self,
        action: &ShortcutChordAction,
        num_times: u32,
    ) -> Vec<SimulatedShortcutAction> {
        let mut actions = Vec::new();
        let suppress_shift = !action.simulated_shortcut.has_shift();

        for i in 0..num_times {
            for (index, chord) in action.simulated_shortcut.chords.iter().enumerate() {
                for &key in &chord.keys {
                    actions.push(SimulatedShortcutAction::Press(key, suppress_shift));
                }

                let is_last_chord = index + 1 == action.simulated_shortcut.chords.len();
                let is_last_iteration = i + 1 == num_times;

                // Only release if NOT the final chord of the final iteration
                if !(is_last_chord && is_last_iteration) {
                    for &key in chord.keys.iter().rev() {
                        actions.push(SimulatedShortcutAction::Release(key, suppress_shift));
                    }
                }
            }
        }

        actions
    }

    pub fn get_end_simulated_shortcut_actions(
        &self,
        action: &ShortcutChordAction,
    ) -> Vec<SimulatedShortcutAction> {
        let suppress_shift = !action.simulated_shortcut.has_shift();
        action
            .simulated_shortcut
            .chords
            .last()
            .into_iter()
            .flat_map(|chord| {
                chord
                    .keys
                    .iter()
                    .rev()
                    .copied()
                    .map(|k| SimulatedShortcutAction::Release(k, suppress_shift))
            })
            .collect()
    }
}

#[derive(Debug)]
pub struct ShortcutChordActionTaskRun {
    join_handle: Option<JoinHandle<Result<()>>>,
    end_simulated_shortcut_actions: Vec<SimulatedShortcutAction>,
}

async fn repeat_shortcut_actions(
    count: u32,
    start: Vec<SimulatedShortcutAction>,
    end: Vec<SimulatedShortcutAction>,
    mut simulate: impl FnMut(Vec<SimulatedShortcutAction>) -> Result<()>,
) -> Result<()> {
    for index in 0..count {
        simulate(start.clone())?;
        if index + 1 < count {
            simulate(end.clone())?;
        }
        tokio::task::yield_now().await;
    }
    Ok(())
}

impl ShortcutChordActionTaskRunner {
    pub fn start(
        &self,
        task: &ChordActionTask,
        action: &ShortcutChordAction,
    ) -> Result<ShortcutChordActionTaskRun> {
        let start_actions = self.get_start_simulated_shortcut_actions(action, 1);
        let end_actions = self.get_end_simulated_shortcut_actions(action);
        let join_handle = if task.num_times > 1 {
            let runner = self.clone();
            let end_actions = end_actions.clone();
            let num_times = task.num_times;
            Some(tauri::async_runtime::spawn(repeat_shortcut_actions(
                num_times,
                start_actions,
                end_actions,
                move |actions| runner.simulate_shortcut_actions(actions),
            )))
        } else {
            self.simulate_shortcut_actions(start_actions)?;
            None
        };

        Ok(ShortcutChordActionTaskRun {
            join_handle,
            end_simulated_shortcut_actions: end_actions,
        })
    }

    pub async fn end(&self, task_run: &mut ShortcutChordActionTaskRun) -> Result<()> {
        let result = if let Some(join_handle) = task_run.join_handle.as_mut() {
            match join_handle.await {
                Ok(result) => result,
                Err(error) => Err(error.into()),
            }
        } else {
            Ok(())
        };
        self.simulate_shortcut_actions(std::mem::take(
            &mut task_run.end_simulated_shortcut_actions,
        ))?;
        result
    }

    pub fn abort(&self, task_run: ShortcutChordActionTaskRun) -> Result<()> {
        if let Some(join_handle) = task_run.join_handle {
            join_handle.abort();
        }
        self.simulate_shortcut_actions(task_run.end_simulated_shortcut_actions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Key;
    use keycode::KeyMappingCode;

    fn captured_role_modifiers() -> crate::models::PhysicalKeyboard {
        use crate::models::{ActivationKeys, KeyEvent};
        use KeyMappingCode::*;
        let mut keyboard = crate::models::PhysicalKeyboard::default();
        keyboard.set_activation_keys(ActivationKeys {
            leader: Key(AltRight),
            push: Key(ControlLeft),
        });
        for code in [AltLeft, AltRight, ControlLeft] {
            keyboard.capture(KeyEvent::Press(Key(code)), false, None);
        }
        keyboard
    }

    #[test]
    fn forwarded_leader_is_suppressed_by_side_and_explicit_modifiers_are_injected() {
        use crate::models::{ActivationKeys, KeyEvent};
        use KeyMappingCode::*;
        use SimulatedShortcutAction::{Press, Release};
        let mut keyboard = captured_role_modifiers();
        let (left, leader, push, a) = (Key(AltLeft), Key(AltRight), Key(ControlLeft), Key(KeyA));
        let mut events = Vec::new();
        simulate_with_modifiers(
            &[
                Press(push, false),
                Press(a, false),
                Release(a, false),
                Release(push, false),
            ],
            &[left, leader, push],
            |key| keyboard.press(key),
            |key, down| {
                events.push((key, down));
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            events,
            [
                (leader, false),
                (push, true),
                (a, true),
                (a, false),
                (push, false),
                (leader, true)
            ]
        );

        events.clear();
        simulate_with_modifiers(
            &[
                Press(left, false),
                Press(a, false),
                Release(a, false),
                Release(left, false),
            ],
            &[left, leader],
            |key| keyboard.press(key),
            |key, down| {
                events.push((key, down));
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            events,
            [
                (leader, false),
                (left, true),
                (a, true),
                (a, false),
                (leader, true)
            ]
        );

        // Push-up can enqueue the shortcut before a settings edit and before Leader-up.
        keyboard.capture(KeyEvent::Release(push), false, None);
        keyboard.set_activation_keys(ActivationKeys::default());
        events.clear();
        simulate_with_modifiers(
            &[
                Press(leader, false),
                Press(a, false),
                Release(a, false),
                Release(leader, false),
            ],
            &[left, leader],
            |key| keyboard.press(key),
            |key, down| {
                events.push((key, down));
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            events,
            [
                (leader, false),
                (leader, true),
                (a, true),
                (a, false),
                (leader, false),
                (leader, true)
            ]
        );
        keyboard.capture(KeyEvent::Release(leader), false, None);
        keyboard.capture(KeyEvent::Press(leader), false, None);
        assert!(!keyboard.press(leader).unwrap().activation_role);
    }

    #[test]
    fn failed_shortcut_restores_only_modifiers_still_held_by_the_user() {
        use crate::models::KeyEvent;
        use KeyMappingCode::*;
        use std::cell::RefCell;
        let leader = Key(AltRight);
        let key = Key(KeyA);
        // The physical release may precede restoration or arrive while it is posted.
        for released_at in [None, Some(key), Some(leader)] {
            let keyboard = RefCell::new(captured_role_modifiers());
            let mut events = Vec::new();
            let result = simulate_with_modifiers(
                &[SimulatedShortcutAction::Press(key, true)],
                &[leader],
                |key| keyboard.borrow().press(key),
                |posted, down| {
                    events.push((posted, down));
                    if down && released_at == Some(posted) {
                        keyboard
                            .borrow_mut()
                            .capture(KeyEvent::Release(leader), false, None);
                    }
                    anyhow::ensure!(posted != key, "injection failed");
                    Ok(())
                },
            );
            assert!(result.is_err());
            let mut expected = vec![(leader, false), (key, true)];
            if released_at != Some(key) {
                expected.push((leader, true));
            }
            if released_at == Some(leader) {
                expected.push((leader, false));
            }
            assert_eq!(events, expected);
        }
    }

    #[test]
    fn a_key_that_cannot_be_injected_leaves_no_modifier_held() {
        use KeyMappingCode::*;
        use SimulatedShortcutAction::{Press, Release};
        let (control, bad) = (Key(ControlLeft), Key(BrightnessUp));
        let run = |actions: &[SimulatedShortcutAction]| {
            let mut events = Vec::new();
            let result = simulate_with_modifiers(
                actions,
                &[],
                |_| None,
                |key, down| {
                    anyhow::ensure!(key != bad, "unsupported key");
                    events.push((key, down));
                    Ok(())
                },
            );
            assert!(result.is_err());
            events
        };
        assert_eq!(
            run(&[Press(control, false), Press(bad, false)]),
            [(control, true), (control, false)]
        );
        // The end of a shortcut whose keys an earlier call pressed.
        assert_eq!(
            run(&[Release(bad, false), Release(control, false)]),
            [(control, false)]
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn shortcut_steps_carry_modifiers_to_media_keys_until_release() {
        use SimulatedShortcutAction::{Press, Release};
        let option = Key(KeyMappingCode::AltLeft);
        let brightness = Key(KeyMappingCode::BrightnessDown);
        let volume = Key(KeyMappingCode::AudioVolumeUp);
        let steps = macos_shortcut_steps(vec![
            Press(option, true),
            Press(brightness, true),
            Release(brightness, true),
            Release(option, true),
            Press(volume, true),
        ])
        .unwrap();
        let media: Vec<_> = steps
            .into_iter()
            .filter_map(|(step, _)| match step {
                ShortcutStep::Media(key, flags, suppress_shift) => {
                    Some((key, flags, suppress_shift))
                }
                ShortcutStep::Key(..) => None,
            })
            .collect();
        assert_eq!(
            media,
            [
                (MediaKey::BrightnessDown, NSEventModifierFlags::Option, true),
                (MediaKey::VolumeUp, NSEventModifierFlags::empty(), true),
            ]
        );
    }

    #[tokio::test]
    async fn finite_shortcut_repetition_releases_between_runs_and_holds_only_the_last() {
        let key = Key(KeyMappingCode::KeyA);
        let mut events = Vec::new();
        repeat_shortcut_actions(
            3,
            vec![SimulatedShortcutAction::Press(key, false)],
            vec![SimulatedShortcutAction::Release(key, false)],
            |actions| {
                events.extend(actions.into_iter().map(|action| match action {
                    SimulatedShortcutAction::Press(_, _) => "press",
                    SimulatedShortcutAction::Release(_, _) => "release",
                }));
                Ok(())
            },
        )
        .await
        .unwrap();
        assert_eq!(events, ["press", "release", "press", "release", "press"]);
    }

    #[tokio::test]
    async fn failed_shortcuts_do_not_continue_the_remaining_repetitions() {
        let mut calls = 0;
        let error = repeat_shortcut_actions(u32::MAX, vec![], vec![], |_| {
            calls += 1;
            anyhow::bail!("simulation failed")
        })
        .await
        .unwrap_err();
        assert_eq!(calls, 1);
        assert_eq!(error.to_string(), "simulation failed");
    }
}
