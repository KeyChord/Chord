use crate::define_observable;
use crate::models::{
    ActivationKeys, CapsActivation, DEFAULT_GLOBAL_PLACEHOLDER_PREFIX, InstantModeModifier,
};
use serde::Serialize;
use typeshare::typeshare;

#[typeshare]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettingsState {
    pub bundle_ids_needing_relaunch: Vec<String>,
    pub cli_command: String,
    pub is_cli_installed: bool,
    pub show_menu_bar_icon: bool,
    pub show_dock_icon: bool,
    pub is_chord_panel_hidden_by_default: bool,
    pub typing_sounds_enabled: bool,
    pub control_space_enabled: bool,
    /// The guided first-run setup has been finished or skipped.
    pub is_onboarding_complete: bool,
    pub is_settings_sidebar_collapsed: bool,
    pub default_global_prefix_for_placeholders: char,
    pub activation_keys: ActivationKeys,
    pub caps_activation: CapsActivation,
    /// Pressed with Leader, or during a chord, to run each key pressed with it at once.
    pub instant_mode_modifier: InstantModeModifier,
    /// Offer beta releases as updates as well as stable ones.
    pub beta_updates_enabled: bool,
}

impl Default for AppSettingsState {
    fn default() -> Self {
        Self {
            bundle_ids_needing_relaunch: vec![],
            cli_command: if cfg!(debug_assertions) {
                "chordd"
            } else {
                "chord"
            }
            .into(),
            is_cli_installed: false,
            show_menu_bar_icon: true,
            show_dock_icon: true,
            is_chord_panel_hidden_by_default: false,
            typing_sounds_enabled: false,
            control_space_enabled: false,
            is_onboarding_complete: false,
            is_settings_sidebar_collapsed: false,
            default_global_prefix_for_placeholders: DEFAULT_GLOBAL_PLACEHOLDER_PREFIX,
            activation_keys: ActivationKeys::default(),
            caps_activation: CapsActivation::default(),
            instant_mode_modifier: InstantModeModifier::default(),
            beta_updates_enabled: crate::app::updater::is_beta_build(),
        }
    }
}

define_observable! {
    pub struct AppSettingsObservable(AppSettingsState);
    id: "settings";
}
