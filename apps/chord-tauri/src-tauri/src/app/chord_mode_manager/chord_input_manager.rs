use super::chord_loops::{ChordLoops, run_plan, select_run_window};
use super::chord_sequence::{ChordSequence, ChordSequenceDispatch, ChordTaskQueue, TaskLane};
use super::instant_mode::{InstantInput, InstantSession, handle_instant_key_event};
use super::session_keys::{QuoteChange, SessionKeys};
use super::typing_sound::TypingSound;
use crate::app::AppHandleExt;
use crate::app::chord_runner::{ChordActionTask, release_chord_sequences};
use crate::app::state::AppSingleton;
use crate::json_store::JsonStoreExt;
use crate::models::{
    ActivationKeys, CapturedKeyEvent, ChordEventTrigger, ChordInputEvent, ChordKeyboardEvent,
    ChordMacroName, ChordMacros, ChordTaskAction, InstantModeModifier, Key, KeyEvent,
    MetaChordCommand, expand_typed_reference, has_pending_escape, select_escape,
};
use crate::state::{
    ChordExecutionObservable, ChordInputObservable, ChordInputState, ChordMacrosObservable,
    ChordMacrosState, MetaChordHint, Observable,
};
use anyhow::{Context, Result, bail};
use keycode::KeyMappingCode;
use nject::injectable;
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::AppHandle;
use tokio::sync::oneshot;

const MACROS_STORE_PATH: &str = "named-macros.json";

/// Where a run comes from, which decides where its result shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunSource {
    /// Typed, and shown in the Hint Panel. `hold` keeps a simulated shortcut pressed until the
    /// chord's keys are released.
    Typed { hold: bool },
    /// The command line or a link. Whoever is typing meanwhile must not see it.
    External,
}

#[injectable]
pub struct ChordInputManager {
    #[inject(Mutex::new(None))]
    active_task_run: Mutex<Option<(ChordInputEvent, oneshot::Sender<()>)>>,
    #[inject(Mutex::new(ChordSequence::default()))]
    sequence: Mutex<ChordSequence>,
    #[inject(ChordTaskQueue::default())]
    task_queue: ChordTaskQueue,
    #[inject(ChordLoops::default())]
    loops: ChordLoops,
    #[inject(TypingSound::default())]
    typing_sound: TypingSound,
    /// Counts executions, so a run that fails later only marks its own chord.
    #[inject(Arc::new(AtomicU64::new(0)))]
    executions: Arc<AtomicU64>,
    handle: AppHandle,
    observable: ChordInputObservable,
    execution_observable: ChordExecutionObservable,
    macros_observable: ChordMacrosObservable,
}

impl ChordInputManager {
    pub(super) fn load_macros(&self) -> Result<()> {
        let definitions = self
            .handle
            .json_store(MACROS_STORE_PATH)?
            .read("definitions")
            .unwrap_or_default();
        let mut sequence = self.sequence.lock();
        sequence.macros = ChordMacros::from_persistent(definitions);
        self.macros_observable.set_state(|_| ChordMacrosState {
            entries: sequence.macros.entries(),
        })
    }

    pub fn update_macro(
        &self,
        target: ChordMacroName,
        value: Option<String>,
        previous: Option<ChordMacroName>,
    ) -> Result<()> {
        let mut sequence = self.sequence.lock();
        sequence
            .macros
            .update(target, value, previous, |definitions| {
                self.handle
                    .json_store(MACROS_STORE_PATH)?
                    .set("definitions", definitions)
            })?;
        self.macros_observable.set_state(|_| ChordMacrosState {
            entries: sequence.macros.entries(),
        })
    }

    pub fn reset(&self) -> Result<()> {
        self.sequence.lock().keys = SessionKeys::default();
        self.end_active_task();
        self.reset_matching_chords()?;
        self.observable.set_state(|_| ChordInputState::default())
    }

    pub fn stop_loops(&self) -> Result<()> {
        self.loops.stop_all(&self.execution_observable)
    }

    pub fn configure_meta_commands(
        &self,
        hints: Vec<MetaChordHint>,
        halt_loop_template: String,
    ) -> Result<()> {
        self.loops
            .configure_meta_commands(&self.execution_observable, hints, halt_loop_template)
    }

    /// Runs a complete chord sequence from the command line or a link. It resolves in a sequence
    /// of its own, so a chord being typed meanwhile keeps its input and its handlers' values.
    pub fn execute_sequence(&self, sequence: &str) -> Result<()> {
        // Errors from here are logged.
        let shown = hide_quoted(sequence);
        let mut own = ChordSequence::default();
        own.macros = self.sequence.lock().macros.clone();
        let resolved = own
            .macros
            .resolve_named(sequence)?
            .with_context(|| format!("`{shown}` references an undefined macro"))?;
        // The parser's own errors repeat the whole sequence.
        let input = Key::parse_sequence(&resolved)
            .ok()
            .with_context(|| format!("`{shown}` has an unknown key or escape"))?;
        let mut dispatch =
            self.resolve_dispatch(&mut own, &input, &[], &[ChordEventTrigger::Input], None)?;
        if dispatch.input_event.is_none() {
            match dispatch.error {
                Some(error) => bail!("`{shown}` can't run: {error}"),
                None => bail!("no chord is configured for `{shown}`"),
            }
        }
        log::info!("{}", describe_run(&input, &dispatch));
        dispatch.description = None;
        let run = self.run_dispatch(dispatch, RunSource::External);
        self.release_scopes(own.reset());
        run
    }

    #[cfg(target_os = "macos")]
    pub fn instant_mode_modifier(&self) -> crate::models::InstantModeModifier {
        self.sequence.lock().keys.instant_modifier
    }

    pub fn activation_keys(&self) -> ActivationKeys {
        self.sequence.lock().keys.activation
    }

    /// The key whose release ends the chord: Push, or the Instant Mode key once it has
    /// taken over.
    pub fn push_key(&self) -> Key {
        self.sequence.lock().keys.push()
    }

    /// `key`, the Instant Mode key, takes over from Push (see `InstantModeModifier`).
    /// Its press, handled next, switches the chord to Instant Mode.
    pub fn take_push(&self, key: Key) {
        self.sequence.lock().keys.take_push(key);
    }

    /// See `SessionKeys::release_push`.
    pub fn release_push(&self, key: Key) {
        self.sequence.lock().keys.release_push(key);
    }

    /// Pin the bindings and the physical modifier snapshot from the activating press.
    /// `instant`: the Instant Mode key, when it started the chord with Leader.
    pub fn begin(
        &self,
        activation: ActivationKeys,
        held_modifiers: &[Key],
        instant_modifier: InstantModeModifier,
        instant: Option<Key>,
    ) {
        self.sequence.lock().keys =
            SessionKeys::new(activation, held_modifiers, instant_modifier, instant);
        if instant.is_some() {
            if let Err(error) = self.observable.set_state(|state| ChordInputState {
                instant_mode: Some(true),
                ..state
            }) {
                log::error!("Failed to show Instant Mode: {error:#}");
            }
        }
        if self.handle.app_state().settings().typing_sounds_enabled() {
            self.typing_sound.prepare();
        }
    }

    /// Before each key event of the chord: the session takes the modifiers the physical
    /// keyboard holds (see `SessionKeys::follow_modifiers`).
    pub fn follow_held_modifiers(&self, input: &CapturedKeyEvent) {
        self.sequence
            .lock()
            .keys
            .follow_modifiers(&input.held_modifiers, &input.event);
    }

    // Called only while Chord mode is active.
    pub fn handle_key_event(&self, key_event: &KeyEvent) -> Result<()> {
        let (KeyEvent::Press(key) | KeyEvent::Release(key)) = key_event;
        let mut sequence = self.sequence.lock();
        let keys = &mut sequence.keys;
        let activation = keys.activation;
        let role_key = keys.is_activation_key(key);
        let push = keys.push();
        let event = keys.chord_event(key_event);
        let instant_session = InstantSession {
            modifier: keys.instant_modifier,
            push: keys.is_instant().then_some(push),
            relock: keys.relocks(),
            run_key: activation.push,
            buffering: keys.buffering(),
        };
        let held: Vec<Key> = keys.chord_keys().copied().collect();
        let fn_held = held.iter().any(|key| key.0 == KeyMappingCode::Fn);
        drop(sequence);
        let fresh_press = !event.repeat;
        let press_triggers = [ChordEventTrigger::Keydown, ChordEventTrigger::Keypress];
        // Releasing Shift makes the block typed while it was held solid.
        if !event.shift_key {
            self.close_block()?;
        }

        if let KeyEvent::Release(key) = key_event {
            let should_end = self
                .active_task_run
                .lock()
                .as_ref()
                .is_some_and(|(input, _)| {
                    activation.leader == *key || input.input.last() == Some(key)
                });
            if should_end {
                self.end_active_task();
            }
        }

        // This is the keyboard entry point used by Chord mode. Instant input runs
        // against a snapshot of the locked first key; it never appends the action key.
        let mut state = self.observable.get_state()?;
        let input_len = state.input.len();
        let instant_mode = state.instant_mode;
        let instant = if fn_held && !role_key {
            InstantInput::Pass
        } else {
            handle_instant_key_event(&mut state, key_event, &event, &held, instant_session)
        };
        if instant == InstantInput::Pass && state.instant_mode != instant_mode {
            let instant_mode = state.instant_mode;
            self.observable.set_state(|state| ChordInputState {
                instant_mode,
                ..state
            })?;
        }
        match instant {
            InstantInput::Execute {
                input,
                quotes,
                hold,
            } => {
                self.observable.set_state(|_| state)?;
                // A held action was triggered by a fresh sequence key.
                if hold {
                    self.play_typing_sound();
                }
                // Push coming up runs what was buffered, as it does to end a chord.
                let triggers: &[ChordEventTrigger] = if hold {
                    &[
                        ChordEventTrigger::Keydown,
                        ChordEventTrigger::Keypress,
                        ChordEventTrigger::Input,
                    ]
                } else {
                    &[ChordEventTrigger::Input]
                };
                return self.execute_input(&input, &quotes, triggers, &event, hold);
            }
            InstantInput::Changed => {
                let typed_prefix = state.input.len() > input_len;
                self.observable.set_state(|_| state)?;
                if typed_prefix {
                    self.play_typing_sound();
                }
                return self.dispatch_current_buffer(
                    if matches!(key_event, KeyEvent::Press(_)) {
                        &press_triggers
                    } else {
                        &[ChordEventTrigger::Keyup]
                    },
                    &event,
                );
            }
            InstantInput::Pass => {}
        }
        if !fresh_press {
            return self.dispatch_current_buffer(&press_triggers, &event);
        }
        let is_shift_pressed = event.shift_key;
        if (!role_key && Key::MODIFIERS.contains(key))
            || event.ctrl_key
            || event.alt_key
            || event.meta_key
            || fn_held
        {
            return self.dispatch_current_buffer(
                if matches!(key_event, KeyEvent::Press(_)) {
                    &press_triggers
                } else {
                    &[ChordEventTrigger::Keyup]
                },
                &event,
            );
        }

        match key_event {
            KeyEvent::Release(key) => {
                self.dispatch_current_buffer(&[ChordEventTrigger::Keyup], &event)?;
                let state = self.observable.get_state()?;
                if *key == push && Self::should_execute_key_buffer_on_release(&state) {
                    self.execute_input(
                        &state.input,
                        &state.quotes,
                        &[ChordEventTrigger::Input],
                        &event,
                        false,
                    )?;
                }
            }
            KeyEvent::Press(key) if *key == activation.leader => {
                let state = self.observable.get_state()?;
                // Blocks alone never run, so Leader repeats the last chord as on an empty buffer.
                if !state.has_loose_keys() {
                    self.dispatch_current_buffer(&press_triggers, &event)?;
                    if let Some(selected) = state.selected_input_event {
                        self.execute_input(
                            &selected.input,
                            &selected.quotes,
                            &[ChordEventTrigger::Input],
                            &event,
                            true,
                        )?;
                    }
                } else {
                    self.execute_input(
                        &state.input,
                        &state.quotes,
                        &[
                            ChordEventTrigger::Keydown,
                            ChordEventTrigger::Keypress,
                            ChordEventTrigger::Input,
                        ],
                        &event,
                        true,
                    )?;
                }
            }
            KeyEvent::Press(key) if *key == activation.push => {
                self.dispatch_current_buffer(&press_triggers, &event)?;
            }
            KeyEvent::Press(Key(KeyMappingCode::Escape)) => {
                self.clear_key_buffer()?;
                self.dispatch_current_buffer(&press_triggers, &event)?;
            }
            KeyEvent::Press(Key(KeyMappingCode::Tab)) => {
                let state = self.observable.get_state()?;
                if tab_toggles_hint_panel(&state.input) {
                    self.handle
                        .app_state()
                        .chord_mode_manager()
                        .panel
                        .toggle()?;
                } else {
                    // Typed escapes other than complete macro references expand only on Tab.
                    let locked_len = if state.instant_mode.is_some() {
                        state.block_len()
                    } else {
                        0
                    };
                    let selected =
                        select_escape(&state.input[locked_len..], &self.sequence.lock().macros)?;
                    if let Some(suffix) = selected {
                        let mut input = state.input[..locked_len].to_vec();
                        input.extend(suffix);
                        let blocks = rebase_blocks(state.blocks, &state.input, &input);
                        self.edit_buffer(input, blocks, state.open_block, state.quotes, false)?;
                    }
                }
                self.dispatch_current_buffer(&press_triggers, &event)?;
            }
            // A quote always opens like an unshifted key, entering insert mode at the
            // start of a step. It ends a block typed before it, since insert mode
            // never sees Shift's release.
            KeyEvent::Press(key @ Key(KeyMappingCode::Quote)) => {
                self.handle_key_press(key, &event, false)?;
            }
            KeyEvent::Press(key) => {
                if is_shift_pressed && Self::should_clear_key_buffer_on_shifted_press(key) {
                    self.clear_key_buffer()?;
                    self.dispatch_current_buffer(&press_triggers, &event)?;
                } else {
                    self.handle_key_press(key, &event, is_shift_pressed)?;
                }
            }
        }
        Ok(())
    }

    fn resolve_dispatch(
        &self,
        sequence: &mut ChordSequence,
        keys: &[Key],
        quotes: &[String],
        triggers: &[ChordEventTrigger],
        keyboard_event: Option<&ChordKeyboardEvent>,
    ) -> Result<ChordSequenceDispatch> {
        let state = self.handle.app_state();
        let frontmost = state.frontmost();
        // It asks macOS about other apps' windows, so only where a sequence starts: the rest of
        // the sequence belongs to the same app.
        if keys.len() <= 1 {
            frontmost.refresh_chord_context()?;
        }
        let raw_event = ChordInputEvent {
            input: keys.to_vec(),
            application_id: frontmost.chord_application()?,
            quotes: quotes.to_vec(),
        };
        sequence.dispatch_command(raw_event, triggers, keyboard_event, |event| {
            state.chord_package_manager().matching_chord_contexts(event)
        })
    }

    fn dispatch_current_buffer(
        &self,
        triggers: &[ChordEventTrigger],
        event: &ChordKeyboardEvent,
    ) -> Result<()> {
        let state = self.observable.get_state()?;
        let dispatch = self.resolve_dispatch(
            &mut self.sequence.lock(),
            &state.input,
            &state.quotes,
            triggers,
            Some(event),
        )?;
        self.run_dispatch(dispatch, RunSource::Typed { hold: false })
    }

    fn end_active_task(&self) {
        if let Some((_, release)) = self.active_task_run.lock().take() {
            let _ = release.send(());
        }
    }

    /// Drops the values handlers kept for these scopes, once the callbacks that are still queued
    /// have run, without holding up later chords.
    fn release_scopes(&self, expired: Vec<String>) {
        if expired.is_empty() {
            return;
        }
        self.task_queue.after_queued(async move {
            if let Err(error) = release_chord_sequences(expired).await {
                log::error!("failed to release chord values: {error:#}");
            }
        });
    }

    fn run_dispatch(&self, mut dispatch: ChordSequenceDispatch, source: RunSource) -> Result<()> {
        if let Some(description) = dispatch.description.take() {
            self.observable.set_state(|mut state| {
                // Keyup callbacks for an emptied buffer must not replace the
                // description of the chord that just completed.
                if state.selected_input_event.is_none() || dispatch.input_event.is_some() {
                    state.description = Some(description);
                }
                state
            })?;
        }
        if let Some(command) = dispatch.meta_command.take() {
            match command {
                MetaChordCommand::Settings => self.handle.app_state().settings().ui.open()?,
                MetaChordCommand::Reload => {
                    self.stop_loops()?;
                    crate::tauri_app::scripting::reload_configs(self.handle.clone());
                }
                MetaChordCommand::Quit => {
                    self.stop_loops()?;
                    self.handle.exit(0);
                }
                MetaChordCommand::Halt(id) => self.loops.halt(id, &self.execution_observable)?,
                MetaChordCommand::SetLayout(layout) => self
                    .handle
                    .app_state()
                    .chord_mode_manager()
                    .panel
                    .set_layout(layout)?,
                MetaChordCommand::CycleLayout => self
                    .handle
                    .app_state()
                    .chord_mode_manager()
                    .panel
                    .cycle_layout()?,
                MetaChordCommand::SetMacro { name, sequence } => {
                    self.update_macro(name, Some(sequence), None)?;
                }
            }
        }
        let loop_run = dispatch
            .plan
            .take()
            .map(|plan| {
                self.loops
                    .reserve(plan.input.clone(), &self.execution_observable)
                    .map(|(id, cancelled)| (id, plan, cancelled))
            })
            .transpose()?;
        self.release_scopes(std::mem::take(&mut dispatch.expired));
        if dispatch.tasks.is_empty() && loop_run.is_none() {
            return Ok(());
        }
        let (run_label, lanes) = {
            let planned = loop_run.iter().flat_map(|(_, plan, _)| &plan.steps);
            let tasks: Vec<_> = dispatch.tasks.iter().chain(planned).collect();
            let label = run_label(
                dispatch
                    .input_event
                    .as_ref()
                    .map(|event| event.input.as_slice()),
                &tasks,
            );
            (label, tasks.into_iter().map(TaskLane::of).collect())
        };
        let release = if let Some(input_event) = dispatch
            .input_event
            .clone()
            .filter(|_| source == RunSource::Typed { hold: true } && loop_run.is_none())
        {
            self.end_active_task();
            let (sender, receiver) = oneshot::channel();
            *self.active_task_run.lock() = Some((input_event, sender));
            Some(receiver)
        } else {
            None
        };
        let report_failure = {
            let observable = self.observable.provide();
            let executions = self.executions.clone();
            let execution = executions.load(Ordering::SeqCst);
            let executed = dispatch.input_event.is_some() && source != RunSource::External;
            move |error: &anyhow::Error| {
                // Only the chord this run executed, and only while it is still shown.
                if !executed || executions.load(Ordering::SeqCst) != execution {
                    return;
                }
                let message = format!("{error:#}");
                if let Err(error) = observable.set_state(|mut state| {
                    if state.selected_input_event.is_some() {
                        state.error = Some(message);
                    }
                    state
                }) {
                    log::error!("failed to show chord error: {error:#}");
                }
            }
        };
        let handle = self.handle.clone();
        let loops = self.loops.clone();
        let execution_observable = self.execution_observable.provide();
        let window_app = dispatch
            .input_event
            .as_ref()
            .map(|event| event.application_id.clone());
        let window_handle = handle.clone();
        self.task_queue.enqueue(lanes, async move {
            let mut loop_run = loop_run;
            // Select the target window outside the handlers, once per run, off the
            // keyboard thread. Callbacks while typing have no completed input to target.
            if let Some(app_id) = window_app {
                select_run_window(
                    &mut dispatch.tasks,
                    loop_run.as_mut().map(|(_, plan, _)| plan),
                    |package| {
                        let state = handle.app_state();
                        let package = state.chord_package_manager().get_package_by_name(package);
                        package.is_none_or(|package| package.may_read_window())
                    },
                    || async move {
                        tauri::async_runtime::spawn_blocking(move || {
                            crate::app::frontmost::focused_window_id(
                                &window_handle,
                                app_id.as_deref(),
                            )
                        })
                        .await
                        .ok()
                        .flatten()
                    },
                )
                .await;
            }
            let result = async {
                let runner = handle.app_state().chord_action_task_runner();
                let mut release = release;
                let count = dispatch.tasks.len();
                for (index, task) in dispatch.tasks.into_iter().enumerate() {
                    if loop_run
                        .as_ref()
                        .is_some_and(|(_, _, cancelled)| *cancelled.borrow())
                    {
                        break;
                    }
                    let mut task_run = runner.start_task(&task)?;
                    if index + 1 == count {
                        if let Some(release) = release.take() {
                            let _ = release.await;
                        }
                    }
                    runner.end_task(&mut task_run).await?;
                }
                Ok::<(), anyhow::Error>(())
            }
            .await;
            if let Err(error) = result {
                log::error!("{run_label} failed: {error:#}");
                report_failure(&error);
                if let Some((id, plan, _)) = loop_run {
                    loops.finish(id, &execution_observable);
                    if !plan.scopes.is_empty() {
                        tauri::async_runtime::spawn(release_chord_sequences(plan.scopes));
                    }
                }
            } else if let Some((id, plan, cancelled)) = loop_run {
                let runs_in_background = plan.runs_in_background;
                let run = async move {
                    let result = run_plan(handle, plan, cancelled).await;
                    loops.finish(id, &execution_observable);
                    if let Err(error) = result {
                        log::error!("{run_label} stopped (loop {id}): {error:#}");
                        report_failure(&error);
                    }
                };
                if runs_in_background {
                    // Only the initializers keep their place in the queue, so a loop never
                    // holds up a later chord. Halting one doesn't go through the queue.
                    tauri::async_runtime::spawn(run);
                } else {
                    run.await;
                }
            }
        });
        Ok(())
    }

    fn reset_matching_chords(&self) -> Result<()> {
        let expired = self.sequence.lock().reset();
        self.release_scopes(expired);
        Ok(())
    }

    fn set_executed_event(&self, event: ChordInputEvent) -> Result<()> {
        self.executions.fetch_add(1, Ordering::SeqCst);
        self.observable.set_state(move |state| {
            let (input, quotes) = state.block_input();
            ChordInputState {
                input,
                quotes,
                inserting: false,
                pressed_input_event: Some(event.clone()),
                selected_input_event: Some(event),
                error: None,
                ..state
            }
        })
    }

    /// Input that cannot run stays on screen like an executed chord, with the
    /// reason in place of the chord's name. Its blocks stay in the buffer.
    fn fail_input(&self, input: &[Key], quotes: &[String], error: String) -> Result<()> {
        log::info!("Chord `{}` did not run: {error}", format_keys(input));
        self.end_active_task();
        self.executions.fetch_add(1, Ordering::SeqCst);
        self.observable.set_state(|state| {
            let (kept_input, kept_quotes) = state.block_input();
            ChordInputState {
                input: kept_input,
                quotes: kept_quotes,
                inserting: false,
                blocks: state.blocks,
                open_block: state.open_block,
                instant_mode: state.instant_mode,
                pressed_input_event: None,
                // Nothing ran, so no application received the chord.
                selected_input_event: Some(ChordInputEvent {
                    input: input.to_vec(),
                    application_id: None,
                    quotes: quotes.to_vec(),
                }),
                description: None,
                error: Some(error),
            }
        })?;
        self.reset_matching_chords()
    }

    fn execute_input(
        &self,
        keys: &[Key],
        quotes: &[String],
        triggers: &[ChordEventTrigger],
        event: &ChordKeyboardEvent,
        hold_input: bool,
    ) -> Result<()> {
        let dispatch = self.resolve_dispatch(
            &mut self.sequence.lock(),
            keys,
            quotes,
            triggers,
            Some(event),
        );
        match dispatch {
            Ok(dispatch) => self.complete_dispatch(keys, quotes, dispatch, hold_input),
            Err(error) => self.fail_input(keys, quotes, format!("{error:#}")),
        }
    }

    fn complete_dispatch(
        &self,
        keys: &[Key],
        quotes: &[String],
        mut dispatch: ChordSequenceDispatch,
        hold_input: bool,
    ) -> Result<()> {
        if let Some(event) = dispatch.input_event.clone() {
            log::info!("{}", describe_run(keys, &dispatch));
            self.set_executed_event(event)?;
            // A command that failed, such as halting a loop that has ended, says so.
            if let Err(error) = self.run_dispatch(dispatch, RunSource::Typed { hold: hold_input }) {
                return self.fail_input(keys, quotes, format!("{error:#}"));
            }
            return self.reset_matching_chords();
        }
        let error = dispatch.error.take();
        self.run_dispatch(dispatch, RunSource::Typed { hold: false })?;
        match error {
            Some(error) => self.fail_input(keys, quotes, error),
            // Chords that only handle keyboard events have no input action to run.
            None => self.clear_loose_keys(),
        }
    }

    fn should_execute_key_buffer_on_release(state: &ChordInputState) -> bool {
        state.has_loose_keys() && state.selected_input_event.is_none()
    }

    /// Backspace removes the last key after the blocks, else the whole last block.
    fn next_key_buffer_for_key_press(key_buffer: &[Key], blocks: &[u32], key: &Key) -> Vec<Key> {
        let mut next_key_buffer = key_buffer.to_vec();
        if key.0 == KeyMappingCode::Backspace {
            let block_ends = blocks.iter().map(|&end| end as usize);
            if block_ends.clone().last() == Some(next_key_buffer.len()) {
                let previous_end = block_ends.rev().nth(1).unwrap_or(0);
                next_key_buffer.truncate(previous_end);
            } else {
                next_key_buffer.pop();
            }
        } else if Key::serialize_sequence(&[*key]).is_some() {
            next_key_buffer.push(*key);
        }
        next_key_buffer
    }

    /// A macro reference expands as soon as the key that completes it is typed.
    fn expand_typed_reference(&self, input: Vec<Key>) -> Vec<Key> {
        expand_typed_reference(&input, &self.sequence.lock().macros).unwrap_or(input)
    }

    /// A key typed with Shift held joins the open block, which takes in every key
    /// after the solid blocks; see `ChordInputState::blocks`.
    fn handle_key_press(&self, key: &Key, event: &ChordKeyboardEvent, shifted: bool) -> Result<()> {
        let state = self.observable.get_state()?;
        let locked_len = if state.instant_mode.is_some() {
            state.block_len()
        } else {
            0
        };
        let mut blocks = state.blocks;
        if state.open_block && !shifted {
            blocks = close_block(&state.input, blocks);
        }
        let mut next_key_buffer = Self::next_key_buffer_for_key_press(&state.input, &blocks, key);
        blocks = rebase_blocks(blocks, &state.input, &next_key_buffer);
        let grew = next_key_buffer.len() > state.input.len();
        if grew {
            let mut expanded = next_key_buffer[..locked_len].to_vec();
            expanded.extend(self.expand_typed_reference(next_key_buffer[locked_len..].to_vec()));
            blocks = rebase_blocks(blocks, &next_key_buffer, &expanded);
            next_key_buffer = expanded;
        }
        self.edit_buffer(
            next_key_buffer,
            blocks,
            shifted && (state.open_block || grew),
            state.quotes,
            key.0 == KeyMappingCode::Quote,
        )?;
        if grew {
            self.play_typing_sound();
        }
        self.dispatch_current_buffer(
            &[ChordEventTrigger::Keydown, ChordEventTrigger::Keypress],
            event,
        )
    }

    fn play_typing_sound(&self) {
        if self.handle.app_state().settings().typing_sounds_enabled() {
            self.typing_sound.play();
        }
    }

    fn close_block(&self) -> Result<()> {
        if !self.observable.get_state()?.open_block {
            return Ok(());
        }
        self.observable.set_state(|state| ChordInputState {
            blocks: close_block(&state.input, state.blocks),
            open_block: false,
            ..state
        })
    }

    fn should_clear_key_buffer_on_shifted_press(key: &Key) -> bool {
        key.0 == KeyMappingCode::Backspace
    }

    /// Esc and Shift+Backspace clear the whole input, blocks included.
    fn clear_key_buffer(&self) -> Result<()> {
        self.observable.set_state(|state| ChordInputState {
            blocks: vec![],
            open_block: false,
            ..state
        })?;
        self.clear_loose_keys()
    }

    /// Clears the input after its blocks.
    fn clear_loose_keys(&self) -> Result<()> {
        self.end_active_task();
        self.observable.set_state(|state| {
            let (input, quotes) = state.block_input();
            ChordInputState {
                input,
                quotes,
                inserting: false,
                selected_input_event: None,
                pressed_input_event: None,
                description: None,
                error: None,
                ..state
            }
        })?;
        self.reset_matching_chords()
    }

    /// Replaces the buffer being typed; see `ChordSequence::edit_quotes`.
    fn edit_buffer(
        &self,
        input: Vec<Key>,
        blocks: Vec<u32>,
        open_block: bool,
        quotes: Vec<String>,
        opened: bool,
    ) -> Result<()> {
        let mut sequence = self.sequence.lock();
        let (quotes, inserting) = sequence.edit_quotes(&input, quotes, opened)?;
        if inserting {
            sequence.keys.open_quote();
        }
        drop(sequence);
        self.observable.set_state(|state| ChordInputState {
            input,
            quotes,
            inserting,
            blocks,
            open_block,
            description: None,
            selected_input_event: None,
            pressed_input_event: None,
            error: None,
            ..state
        })
    }

    pub fn is_inserting(&self) -> bool {
        self.observable
            .get_state()
            .is_ok_and(|state| state.inserting)
    }

    /// Returns true when the user cancels the open quote and its chord.
    pub fn handle_insert_key_event(&self, key_event: &KeyEvent) -> Result<bool> {
        let mut text = self
            .observable
            .get_state()?
            .quotes
            .pop()
            .unwrap_or_default();
        let previous_len = text.len();
        // The OS keeps toggling Caps Lock on a plain Caps press, so read it as typed.
        let caps_lock = matches!(key_event, KeyEvent::Press(key) if key.is_letter())
            && crate::app::keyboard::AppKeyboard::get_caps_lock().unwrap_or_else(|error| {
                log::debug!("Failed to read the Caps Lock toggle: {error:#}");
                false
            });
        match self
            .sequence
            .lock()
            .keys
            .type_into_quote(&mut text, key_event, caps_lock)
        {
            QuoteChange::Cancelled => return Ok(true),
            QuoteChange::Unchanged => return Ok(false),
            QuoteChange::Edited => {}
        }
        let typed_character = text.len() > previous_len;
        self.observable.set_state(|mut state| {
            if let Some(quote) = state.quotes.last_mut() {
                *quote = text;
            }
            state
        })?;
        if typed_character {
            self.play_typing_sound();
        }
        Ok(false)
    }

    /// Pressing the activation gesture again closes the quote with Push held.
    pub fn finish_insert(&self, held_modifiers: &[Key]) -> Result<()> {
        let state = self.observable.get_state()?;
        let mut input = state.input;
        input.push(Key(KeyMappingCode::Quote));
        self.edit_buffer(
            input.clone(),
            state.blocks,
            state.open_block,
            state.quotes.clone(),
            false,
        )?;
        let dispatch = {
            let mut sequence = self.sequence.lock();
            sequence.keys.resume(held_modifiers);
            let triggers = [ChordEventTrigger::Keydown];
            self.resolve_dispatch(&mut sequence, &input, &state.quotes, &triggers, None)?
        };
        self.run_dispatch(dispatch, RunSource::Typed { hold: false })
    }
}

/// `blocks` with the keys of `input` after them made solid as one more block.
fn close_block(input: &[Key], mut blocks: Vec<u32>) -> Vec<u32> {
    let end = input.len() as u32;
    if blocks.last().is_none_or(|&last| last < end) {
        blocks.push(end);
    }
    blocks
}

/// `blocks` after the input changes from `before` to `after`: no block extends past
/// the first changed key, and blocks left empty are dropped.
fn rebase_blocks(blocks: Vec<u32>, before: &[Key], after: &[Key]) -> Vec<u32> {
    let kept = before
        .iter()
        .zip(after)
        .take_while(|(before, after)| before == after)
        .count() as u32;
    let mut rebased = Vec::with_capacity(blocks.len());
    for end in blocks {
        let end = end.min(kept);
        if end > rebased.last().copied().unwrap_or(0) {
            rebased.push(end);
        }
    }
    rebased
}

/// Tab shows or hides the Hint Panel, unless a typed escape waits for it: then Tab
/// belongs to the escape, whether or not anything matches what was typed.
fn tab_toggles_hint_panel(input: &[Key]) -> bool {
    !has_pending_escape(input)
}

/// The sequence up to its first `'`, for the log. Everything after it is left out: a macro's
/// body or an unfinished chord can hold a quote at any position.
fn hide_quoted(sequence: &str) -> String {
    match sequence.split_once('\'') {
        Some((shown, _)) => format!("{shown}'…"),
        None => sequence.to_owned(),
    }
}

/// The keys as a chord sequence, such as `r,p`, for the log.
fn format_keys(keys: &[Key]) -> String {
    let sequence = Key::serialize_sequence(keys).unwrap_or_else(|| {
        let keys: Vec<_> = keys.iter().map(ToString::to_string).collect();
        keys.join(" ")
    });
    hide_quoted(&sequence)
}

/// The log line for input that runs: the keys, the chord's name, the focused app and every
/// task. Text typed into quotes never appears, since the description would quote it.
fn describe_run(keys: &[Key], dispatch: &ChordSequenceDispatch) -> String {
    let tasks: Vec<_> = dispatch
        .tasks
        .iter()
        .chain(dispatch.plan.iter().flat_map(|plan| &plan.steps))
        .collect();
    let typing = tasks
        .iter()
        .any(|task| matches!(task.action, ChordTaskAction::Type(_)));
    let mut line = format!("Running chord `{}`", format_keys(keys));
    if let Some(description) = dispatch.description.as_ref().filter(|_| !typing) {
        line.push_str(&format!(" \"{description}\""));
    }
    if let Some(app) = dispatch
        .input_event
        .as_ref()
        .and_then(|event| event.application_id.as_deref())
    {
        line.push_str(&format!(" in {app}"));
    }
    if let Some(command) = &dispatch.meta_command {
        let command = match command {
            // The macro's body may hold quoted text.
            MetaChordCommand::SetMacro { name, .. } => format!("SetMacro {name:?}"),
            command => format!("{command:?}"),
        };
        line.push_str(&format!(" → Chord command {command}"));
    }
    if let Some(plan) = &dispatch.plan {
        line.push_str(&format!(" → plan of {} step(s)", plan.steps.len()));
    }
    if !tasks.is_empty() {
        let tasks: Vec<_> = tasks.iter().map(|task| task.summary()).collect();
        line.push_str(&format!(" → {}", tasks.join("; ")));
    }
    line
}

/// Names the chord in errors from its run, such as `Chord \`r,p\` (@keychord/chords-rift)`.
fn run_label(input: Option<&[Key]>, tasks: &[&ChordActionTask]) -> String {
    let input = input
        .or_else(|| tasks.first().map(|task| task.event.input.as_slice()))
        .filter(|input| !input.is_empty());
    let mut label = match input {
        Some(input) => format!("Chord `{}`", format_keys(input)),
        None => "Chord".to_string(),
    };
    let mut packages: Vec<&str> = Vec::new();
    for task in tasks {
        if !packages.contains(&task.package_name.as_str()) {
            packages.push(&task.package_name);
        }
    }
    if !packages.is_empty() {
        label.push_str(&format!(" ({})", packages.join(", ")));
    }
    label
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_log_names_the_chord_and_its_tasks_but_never_typed_text() {
        use crate::models::{ShellChordAction, TypeChordAction};

        let keys = Key::parse_sequence("r,p").unwrap();
        let event = ChordInputEvent {
            input: keys.clone(),
            application_id: Some("com.apple.finder".into()),
            quotes: vec![],
        };
        let task = |action| ChordActionTask {
            package_name: "@keychord/chords-rift".into(),
            initiator_file_pathslug: "chords/macos.toml".into(),
            event: event.clone(),
            action,
            num_times: 1,
        };
        let shell = task(ChordTaskAction::Shell(ShellChordAction {
            command: "rift service start".into(),
        }));
        let dispatch = ChordSequenceDispatch {
            tasks: vec![shell],
            input_event: Some(event.clone()),
            description: Some("Rift: Play (Start)".into()),
            ..Default::default()
        };
        assert_eq!(
            describe_run(&keys, &dispatch),
            "Running chord `r,p` \"Rift: Play (Start)\" in com.apple.finder → \
             @keychord/chords-rift: shell `rift service start`"
        );
        assert_eq!(
            run_label(Some(&keys), &dispatch.tasks.iter().collect::<Vec<_>>()),
            "Chord `r,p` (@keychord/chords-rift)"
        );

        let typed = task(ChordTaskAction::Type(TypeChordAction {
            text: "hunter2".into(),
            intervals_ms: vec![],
        }));
        let dispatch = ChordSequenceDispatch {
            tasks: vec![typed],
            input_event: Some(event),
            description: Some("Type 'hunter2'".into()),
            ..Default::default()
        };
        // Text notation and expanded macros hold the text in the keys themselves.
        let line = describe_run(&Key::parse_sequence("02'hunter2'").unwrap(), &dispatch);
        assert!(line.starts_with("Running chord `02'…`"), "{line}");
        assert!(!line.contains("hunter2"), "{line}");
        assert!(line.ends_with("type 7 characters"), "{line}");

        let setter = ChordSequenceDispatch {
            meta_command: Some(MetaChordCommand::SetMacro {
                name: ChordMacroName::Buffer(1),
                sequence: r"02ab'\n'hunter2'".into(),
            }),
            ..Default::default()
        };
        let keys = Key::parse_sequence(r"0b102ab'\n'hunter2'").unwrap();
        let line = describe_run(&keys, &setter);
        assert!(!line.contains("hunter2"), "{line}");
    }

    #[test]
    fn insert_mode_types_text_in_event_order_and_ignores_keys_held_from_chord_mode() {
        use KeyEvent::{Press, Release};
        use KeyMappingCode::*;
        let mut text = String::new();
        let mut keys = SessionKeys::new(
            ActivationKeys::default(),
            &[],
            InstantModeModifier::default(),
            None,
        );
        keys.chord_event(&Press(Key(Quote)));
        keys.open_quote();
        let mut apply = |text: &mut String, events: &[KeyEvent], caps_lock: bool| {
            for event in events {
                keys.type_into_quote(text, event, caps_lock);
            }
        };
        // Space and the quote were held to open insert mode: their repeats type nothing.
        apply(
            &mut text,
            &[
                Press(Key(Space)),
                Press(Key(Quote)),
                Release(Key(Quote)),
                Release(Key(Space)),
            ],
            false,
        );
        assert_eq!(text, "");
        // Shift follows the event order, so a fast release still types uppercase.
        apply(
            &mut text,
            &[
                Press(Key(ShiftLeft)),
                Press(Key(KeyH)),
                Release(Key(ShiftLeft)),
                Release(Key(KeyH)),
                Press(Key(KeyI)),
                Press(Key(KeyI)),
                Release(Key(KeyI)),
                Press(Key(Space)),
                Release(Key(Space)),
                Press(Key(Quote)),
                Release(Key(Quote)),
                Press(Key(MetaLeft)),
                Press(Key(KeyV)),
                Release(Key(KeyV)),
                Release(Key(MetaLeft)),
                Press(Key(Enter)),
                Press(Key(ArrowLeft)),
            ],
            false,
        );
        assert_eq!(text, "Hii '\n");
        apply(
            &mut text,
            &[Press(Key(Backspace)), Press(Key(Backspace))],
            false,
        );
        assert_eq!(text, "Hii ");
        // Caps Lock capitalizes letters only, and Shift keeps them capitalized.
        apply(
            &mut text,
            &[
                Press(Key(KeyO)),
                Press(Key(Digit1)),
                Press(Key(ShiftLeft)),
                Press(Key(KeyK)),
                Press(Key(Digit1)),
                Release(Key(ShiftLeft)),
            ],
            true,
        );
        assert_eq!(text, "Hii O1K!");
    }

    #[test]
    fn backspace_edits_the_buffer_and_non_text_keys_preserve_it() {
        let buffer = Key::parse_sequence("j,a").unwrap();
        assert_eq!(
            ChordInputManager::next_key_buffer_for_key_press(
                &buffer,
                &[],
                &Key(KeyMappingCode::Backspace)
            ),
            Key::parse_sequence("j,").unwrap()
        );
        assert_eq!(
            ChordInputManager::next_key_buffer_for_key_press(
                &buffer,
                &[],
                &Key(KeyMappingCode::ShiftLeft)
            ),
            buffer
        );
        // Enter is entered like arrows and every other key with sequence notation.
        for key in [KeyMappingCode::ArrowLeft, KeyMappingCode::Enter] {
            let mut expected = buffer.clone();
            expected.push(Key(key));
            assert_eq!(
                ChordInputManager::next_key_buffer_for_key_press(&buffer, &[], &Key(key)),
                expected
            );
        }
        assert!(
            ChordInputManager::next_key_buffer_for_key_press(
                &[],
                &[],
                &Key(KeyMappingCode::Backspace)
            )
            .is_empty()
        );
    }

    #[test]
    fn backspace_removes_keys_after_the_blocks_then_one_whole_block() {
        let backspace = |buffer: &str, blocks: &[u32]| {
            let before = Key::parse_sequence(buffer).unwrap();
            let after = ChordInputManager::next_key_buffer_for_key_press(
                &before,
                blocks,
                &Key(KeyMappingCode::Backspace),
            );
            let blocks = rebase_blocks(blocks.to_vec(), &before, &after);
            (Key::serialize_sequence(&after).unwrap(), blocks)
        };
        // Blocks `g` and `de`, then the loose `f`.
        assert_eq!(backspace("gdef", &[1, 3]), ("gde".into(), vec![1, 3]));
        assert_eq!(backspace("gde", &[1, 3]), ("g".into(), vec![1]));
        assert_eq!(backspace("g", &[1]), ("".into(), vec![]));
    }

    #[test]
    fn handler_events_take_modifiers_from_the_keys_held_in_event_order() {
        use KeyEvent::{Press, Release};
        use KeyMappingCode::*;
        let mut session = SessionKeys::default();
        let mut track = |event: KeyEvent| session.chord_event(&event);
        // Shift+; then Shift released before `;`: the press is shifted, the release not.
        assert!(track(Press(Key(ShiftLeft))).shift_key);
        let semicolon = track(Press(Key(Semicolon)));
        assert!(semicolon.shift_key && !semicolon.repeat);
        assert!(!track(Release(Key(ShiftLeft))).shift_key);
        assert!(!track(Release(Key(Semicolon))).shift_key);
        // A press of a key already held is a repeat.
        assert!(!track(Press(Key(KeyL))).repeat);
        assert!(track(Press(Key(KeyL))).repeat);
        // Modifiers held as Chord mode began count from the first key.
        let mut session = SessionKeys::new(
            ActivationKeys::default(),
            &[Key(ShiftRight)],
            InstantModeModifier::default(),
            None,
        );
        assert!(session.chord_event(&Press(Key(KeyG))).shift_key);
    }

    #[test]
    fn shift_blocks_take_in_loose_keys_and_stay_after_a_run() {
        let state = |input: &str, blocks: &[u32], open_block: bool| ChordInputState {
            input: Key::parse_sequence(input).unwrap(),
            blocks: blocks.to_vec(),
            open_block,
            ..Default::default()
        };
        // `g`, then Shift+d: the open block is everything after the solid blocks.
        let open = state("gd", &[], true);
        assert!(!open.has_loose_keys());
        assert_eq!(open.block_input().0, open.input);
        // Releasing Shift makes it one solid block; Shift+a after that is another.
        assert_eq!(close_block(&open.input, open.blocks.clone()), vec![2]);
        assert_eq!(
            close_block(&Key::parse_sequence("gda").unwrap(), vec![2]),
            vec![2, 3]
        );
        // Closing twice adds nothing.
        assert_eq!(close_block(&open.input, vec![2]), vec![2]);
        // Only keys after the blocks run, and a run keeps the blocks.
        let typed = state("gde", &[2], false);
        assert!(typed.has_loose_keys());
        assert_eq!(typed.block_input().0, Key::parse_sequence("gd").unwrap());
        assert!(!state("gd", &[2], false).has_loose_keys());
        assert!(!ChordInputState::default().has_loose_keys());
    }

    #[test]
    fn blocks_keep_their_quote_texts() {
        let quote = Key(KeyMappingCode::Quote);
        let mut input = vec![quote, quote, Key(KeyMappingCode::KeyA)];
        let block_len = input.len() as u32;
        input.extend([Key(KeyMappingCode::Enter), quote, quote]);
        let state = ChordInputState {
            input,
            quotes: vec!["hi".into(), "there".into()],
            blocks: vec![block_len],
            ..Default::default()
        };
        let (input, quotes) = state.block_input();
        assert_eq!(input.len(), 3);
        assert_eq!(quotes, vec!["hi".to_owned()]);
    }

    #[test]
    fn edits_cut_blocks_at_the_first_changed_key() {
        let keys = |input: &str| Key::parse_sequence(input).unwrap();
        // Appending keeps every block.
        assert_eq!(
            rebase_blocks(vec![1, 3], &keys("gde"), &keys("gdef")),
            vec![1, 3]
        );
        // An expansion that replaces keys from index 2 ends the second block there.
        assert_eq!(
            rebase_blocks(vec![1, 3], &keys("gde"), &keys("gdxy")),
            vec![1, 2]
        );
        // A block left empty is dropped.
        assert_eq!(
            rebase_blocks(vec![1, 3], &keys("gde"), &keys("gxy")),
            vec![1]
        );
        assert_eq!(
            rebase_blocks(vec![1], &keys("g"), &keys("x")),
            Vec::<u32>::new()
        );
    }

    #[test]
    fn tab_toggles_the_hint_panel_unless_an_escape_waits_for_it() {
        // Typing produces each character's key; escapes are never parsed as notation.
        let typed = |input: &str| -> Vec<Key> {
            input
                .chars()
                .map(|c| c.to_string().parse().unwrap())
                .collect()
        };
        // An empty buffer, ordinary keys, and a numbered buffer, which needs no Tab.
        for input in ["", "gd", r"b\1c"] {
            assert!(tab_toggles_hint_panel(&typed(input)), "{input}");
        }
        // The escape keeps Tab even when nothing matches what was typed.
        for input in [r"\", r"a\u", r"a\up", r"gd\zz", r"\size="] {
            assert!(!tab_toggles_hint_panel(&typed(input)), "{input}");
        }
    }

    #[test]
    fn key_repeat_is_observed_without_reinserting_the_character() {
        let mut session = SessionKeys::default();
        let key = Key(KeyMappingCode::KeyJ);
        assert!(!session.chord_event(&KeyEvent::Press(key)).repeat);
        assert!(session.chord_event(&KeyEvent::Press(key)).repeat);
        assert!(!session.chord_event(&KeyEvent::Release(key)).repeat);
        assert!(!session.chord_event(&KeyEvent::Press(key)).repeat);
    }
}
