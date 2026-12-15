use crate::define_observable;
use crate::models::{
    ActivationKeys, CapsActivation, DEFAULT_GLOBAL_PLACEHOLDER_PREFIX, InstantActivation,
    InstantModeModifier,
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
    /// Held after a global prefix to run each key pressed with it at once.
    pub instant_mode_modifier: InstantModeModifier,
    /// Starting a chord in Instant Mode with the Instant Mode key and Push.
    pub instant_activation: InstantActivation,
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
            instant_activation: InstantActivation::default(),
            beta_updates_enabled: crate::app::updater::is_beta_build(),
        }
    }
}

define_observable! {
    pub struct AppSettingsObservable(AppSettingsState);
    id: "settings";
}

impl AppSettingsObservable {
    /// Ordinary observable updates hold a shared lock while copying, editing and publishing
    /// the state. An activation change must exclude them throughout its disk and input updates
    /// so another settings writer cannot publish a snapshot with the old keys afterward.
    pub fn update_activation_keys(
        &self,
        apply: impl FnOnce() -> anyhow::Result<ActivationKeys>,
    ) -> anyhow::Result<()> {
        self.update_input_preferences(|settings| {
            settings.activation_keys = apply()?;
            Ok(())
        })
    }

    pub fn update_input_preferences(
        &self,
        update: impl FnOnce(&mut AppSettingsState) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let _guard = self
            .mutex
            .write()
            .map_err(|_| anyhow::anyhow!("settings lock poisoned"))?;
        let mut settings = self.state.get()?;
        update(&mut settings)?;
        Ok(self.state.set(settings)?)
    }
}

#[cfg(test)]
mod activation_keys_tests {
    use super::*;
    use crate::state::Observable;
    use std::sync::Barrier;

    fn observable() -> AppSettingsObservable {
        AppSettingsObservable {
            state: observable_property::ObservableProperty::new(AppSettingsState::default()),
            mutex: Default::default(),
        }
    }

    #[test]
    fn failed_activation_save_keeps_the_published_binding() {
        let settings = observable();
        let previous = ActivationKeys::parse(None, "Tab").unwrap();
        settings.update_activation_keys(|| Ok(previous)).unwrap();
        assert!(
            settings
                .update_activation_keys(|| anyhow::bail!("disk is full"))
                .is_err()
        );
        assert_eq!(settings.get_state().unwrap().activation_keys, previous);
    }

    #[test]
    fn another_settings_write_cannot_publish_stale_activation_keys() {
        let settings = observable();
        let keys = ActivationKeys::parse(Some("KeyJ"), "Space").unwrap();
        let saving = Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                saving.wait();
                settings
                    .set_state(|mut state| {
                        state.typing_sounds_enabled = true;
                        state
                    })
                    .unwrap();
            });
            settings
                .update_activation_keys(|| {
                    saving.wait();
                    // All ordinary settings writes need a read guard before taking their snapshot.
                    assert!(settings.mutex.try_read().is_err());
                    Ok(keys)
                })
                .unwrap();
        });
        let state = settings.get_state().unwrap();
        assert!(state.typing_sounds_enabled);
        assert_eq!(state.activation_keys, keys);
    }
}
