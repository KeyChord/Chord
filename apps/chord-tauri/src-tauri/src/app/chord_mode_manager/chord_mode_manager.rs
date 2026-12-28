#[cfg(target_os = "macos")]
use super::{NativeSurfaceRect, PanelExtent};
use crate::app::AppHandleExt;
use crate::app::chord_mode_manager::{ChordInputManager, ChordModePanel};
use crate::models::{ActivationKeys, Key};
use anyhow::Result;
use nject::injectable;
use tauri::{AppHandle, Listener};

#[injectable]
pub struct ChordModeManager {
    pub panel: ChordModePanel,
    pub input_manager: ChordInputManager,

    handle: AppHandle,
}

impl ChordModeManager {
    pub(super) fn init(&self) -> Result<()> {
        self.input_manager.load_macros()?;
        self.panel.init()?;

        #[cfg(target_os = "macos")]
        {
            let surface_window = self.panel.get_or_create_window()?;
            let extent_handle = self.handle.clone();
            surface_window.listen(
                "chorder-panel-extent",
                move |event| match serde_json::from_str::<PanelExtent>(event.payload()) {
                    Ok(extent) => {
                        let panel = &extent_handle.app_state().chord_mode_manager().panel;
                        if let Err(error) = panel.fit_to_card(extent) {
                            log::error!("Failed to fit the Hint Panel to its card: {error:#}");
                        }
                    }
                    Err(error) => log::error!("Failed to parse the Hint Panel's extent: {error}"),
                },
            );
            let surface_handle = self.handle.clone();
            let listener_window = surface_window.clone();
            let listener_window2 = surface_window.clone();
            listener_window.listen(
                "chorder-surface-rect",
                move |event| match serde_json::from_str::<NativeSurfaceRect>(event.payload()) {
                    Ok(rect) => {
                        if let Err(error) = ChordModePanel::configure_window_surface(
                            &listener_window2,
                            surface_handle.clone(),
                            rect,
                        ) {
                            log::error!("Failed to configure native chorder surface: {error}");
                        }
                    }
                    Err(error) => {
                        log::error!("Failed to parse chorder surface rect: {error}");
                    }
                },
            );
        }
        Ok(())
    }

    pub fn stop_loops(&self) -> Result<()> {
        self.input_manager.stop_loops()
    }

    pub fn configure_meta_commands(
        &self,
        hints: Vec<crate::state::MetaChordHint>,
        halt_loop_template: String,
    ) -> Result<()> {
        self.input_manager
            .configure_meta_commands(hints, halt_loop_template)
    }

    /// `instant`: the Instant Mode key, when it started the chord with Leader.
    pub fn ensure_active(
        &self,
        activation: ActivationKeys,
        held_modifiers: &[Key],
        instant: Option<Key>,
    ) {
        log::debug!("Activating Chord Mode");
        let settings = self.handle.app_state().settings();
        self.input_manager.begin(
            activation,
            held_modifiers,
            settings.instant_mode_modifier(),
            instant,
        );
        let is_hint_panel_hidden = settings.is_hint_panel_hidden_by_default();
        // The panel only shows the chord. Whatever goes wrong with it, and however long
        // it takes to draw, Chord Mode is active and takes the next key.
        if let Err(error) = self.panel.present(!is_hint_panel_hidden) {
            log::error!("Failed to show the Hint Panel: {error:#}");
        }
    }

    pub fn ensure_inactive(&self) -> Result<()> {
        let hidden = self.panel.ensure_hidden();
        self.input_manager.reset()?;
        hidden
    }
}
