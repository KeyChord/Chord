use crate::app::AppHandleExt;
use crate::app::settings::settings_ui::SettingsUi;
use crate::models::{
    ActivationKeys, CapsActivation, DEFAULT_GLOBAL_PLACEHOLDER_PREFIX, InstantActivation,
    InstantModeModifier, parse_global_placeholder_prefix,
};
use crate::startup::APP_STATE_STORE_PATH;
use crate::state::{AppSettingsObservable, AppSettingsState, Observable};
use crate::tray::TRAY_ID;
use anyhow::Context;
use nject::injectable;
use tauri::AppHandle;
use tauri_plugin_store::StoreExt;

#[injectable]
pub struct AppSettings {
    pub ui: SettingsUi,
    observable: AppSettingsObservable,
    pub(super) handle: AppHandle,
}

impl AppSettings {
    pub fn activation_keys(&self) -> ActivationKeys {
        self.observable
            .get_state()
            .map(|state| state.activation_keys)
            .unwrap_or_default()
    }

    pub(super) fn load_activation_keys(&self) -> anyhow::Result<()> {
        self.observable.update_activation_keys(|| {
            let store = self.handle.store(APP_STATE_STORE_PATH)?;
            let keys = saved_activation_keys(store.get(ACTIVATION_KEYS_KEY));
            self.handle.app_state().keyboard().set_activation_keys(keys);
            Ok(keys)
        })
    }

    pub fn set_activation_keys(&self, leader: Option<&str>, push: &str) -> anyhow::Result<()> {
        let keys = ActivationKeys::parse(leader, push)?;
        self.observable.update_activation_keys(|| {
            self.save_preference(ACTIVATION_KEYS_KEY, serde_json::to_value(keys)?)
                .context("failed to save activation keys")?;
            self.handle.app_state().keyboard().set_activation_keys(keys);
            Ok(keys)
        })?;
        #[cfg(target_os = "macos")]
        if let Err(error) = self.handle.app_state().app_updater().refresh_tray() {
            log::warn!("Could not refresh activation keys in the tray menu: {error:#}");
        }
        Ok(())
    }

    pub(super) fn load_caps_activation(&self) -> anyhow::Result<()> {
        self.observable.update_input_preferences(|settings| {
            let store = self.handle.store(APP_STATE_STORE_PATH)?;
            let activation = store
                .get(CAPS_ACTIVATION_KEY)
                .and_then(|value| serde_json::from_value::<CapsActivation>(value).ok())
                .filter(|saved| CapsActivation::WINDOW_MS.contains(&saved.window_ms))
                .unwrap_or_default();
            self.handle
                .app_state()
                .keyboard()
                .set_caps_activation(activation);
            settings.caps_activation = activation;
            Ok(())
        })
    }

    pub fn set_caps_activation(&self, activation: CapsActivation) -> anyhow::Result<()> {
        self.observable.update_input_preferences(|settings| {
            self.save_preference(CAPS_ACTIVATION_KEY, serde_json::to_value(activation)?)?;
            self.handle
                .app_state()
                .keyboard()
                .set_caps_activation(activation);
            settings.caps_activation = activation;
            Ok(())
        })
    }

    fn save_preference(&self, key: &str, value: serde_json::Value) -> anyhow::Result<()> {
        let store = self.handle.store(APP_STATE_STORE_PATH)?;
        let previous = store.get(key);
        store.set(key, value);
        if let Err(error) = store.save() {
            if let Some(previous) = previous {
                store.set(key, previous);
            } else {
                store.delete(key);
            }
            return Err(error.into());
        }
        Ok(())
    }

    fn cli_destination(&self, command: &str) -> anyhow::Result<std::path::PathBuf> {
        #[cfg(target_os = "macos")]
        let directory = std::path::PathBuf::from("/usr/local/bin");
        #[cfg(target_os = "linux")]
        let directory = tauri::Manager::path(&self.handle)
            .home_dir()?
            .join(".local/bin");
        #[cfg(windows)]
        let directory = tauri::Manager::path(&self.handle)
            .local_data_dir()?
            .join("Microsoft/WindowsApps");
        Ok(directory.join(if cfg!(windows) {
            format!("{command}.cmd")
        } else {
            command.to_owned()
        }))
    }

    pub fn refresh_cli_installation(&self) -> anyhow::Result<()> {
        let executable = cli_executable()?;
        self.observable.try_set_state(|mut state| {
            state.is_cli_installed =
                super::cli::is_installed(&self.cli_destination(&state.cli_command)?, &executable)?;
            Ok(state)
        })
    }

    pub fn install_cli(&self) -> anyhow::Result<()> {
        let state = self.observable.get_state()?;
        let destination = self.cli_destination(&state.cli_command)?;
        super::cli::install(&cli_executable()?, &destination)?;
        self.refresh_cli_installation()
    }

    pub fn apply_all(&self) -> anyhow::Result<()> {
        let state = self.observable.get_state()?;
        self.apply_state(&state)
    }

    pub fn toggle_menu_bar_icon(&self) -> anyhow::Result<()> {
        self.update_state(|state| {
            state.show_menu_bar_icon = !state.show_menu_bar_icon;
        })
    }

    pub fn toggle_dock_icon(&self) -> anyhow::Result<()> {
        self.update_state(|state| {
            state.show_dock_icon = !state.show_dock_icon;
        })
    }

    pub fn toggle_hide_hint_panel_by_default(&self) -> anyhow::Result<()> {
        self.update_state(|state| {
            state.is_chord_panel_hidden_by_default = !state.is_chord_panel_hidden_by_default;
        })
    }

    /// Whether chord mode starts with the Hint Panel hidden; Tab reveals it.
    pub fn is_hint_panel_hidden_by_default(&self) -> bool {
        self.observable
            .get_state()
            .is_ok_and(|state| state.is_chord_panel_hidden_by_default)
    }

    pub fn typing_sounds_enabled(&self) -> bool {
        self.observable
            .get_state()
            .is_ok_and(|state| state.typing_sounds_enabled)
    }

    pub fn set_typing_sounds_enabled(&self, enabled: bool) -> anyhow::Result<()> {
        self.observable.try_set_state(|mut state| {
            self.save_preference(TYPING_SOUNDS_ENABLED_KEY, enabled.into())
                .context("failed to save the typing sounds preference")?;
            state.typing_sounds_enabled = enabled;
            Ok(state)
        })
    }

    pub fn set_control_space_enabled(&self, enabled: bool) -> anyhow::Result<()> {
        self.observable.try_set_state(|mut state| {
            self.save_preference(CONTROL_SPACE_ENABLED_KEY, enabled.into())
                .context("failed to save the Control+Space preference")?;
            #[cfg(target_os = "macos")]
            self.handle
                .app_state()
                .keyboard()
                .set_control_space_enabled(enabled);
            state.control_space_enabled = enabled;
            Ok(state)
        })
    }

    pub fn default_global_prefix_for_placeholders(&self) -> anyhow::Result<char> {
        Ok(self
            .observable
            .get_state()?
            .default_global_prefix_for_placeholders)
    }

    pub fn set_default_global_prefix_for_placeholders(&self, value: &str) -> anyhow::Result<()> {
        let symbol = parse_global_placeholder_prefix(value)?;
        self.observable.try_set_state(|mut state| {
            self.save_preference(
                DEFAULT_GLOBAL_PREFIX_FOR_PLACEHOLDERS_KEY,
                symbol.to_string().into(),
            )
            .context("failed to save the default global prefix")?;
            state.default_global_prefix_for_placeholders = symbol;
            Ok(state)
        })
    }

    /// The key held for Instant Mode; see `InstantModeModifier`.
    pub fn instant_mode_modifier(&self) -> InstantModeModifier {
        self.observable
            .get_state()
            .map(|state| state.instant_mode_modifier)
            .unwrap_or_default()
    }

    /// Writes only its own key, as `set_default_global_prefix_for_placeholders` does.
    /// Takes effect the next time Chord mode begins.
    pub fn set_instant_mode_modifier(&self, modifier: InstantModeModifier) -> anyhow::Result<()> {
        self.observable.try_set_state(|mut state| {
            self.save_preference(INSTANT_MODE_MODIFIER_KEY, serde_json::to_value(modifier)?)
                .context("failed to save the Instant Mode key")?;
            state.instant_mode_modifier = modifier;
            self.handle
                .app_state()
                .keyboard()
                .set_instant_activation(state.instant_activation, modifier);
            Ok(state)
        })
    }

    /// Starting a chord in Instant Mode with the Instant Mode key and Push; see
    /// `InstantActivation`. Applies from the next key.
    pub fn set_instant_activation(&self, activation: InstantActivation) -> anyhow::Result<()> {
        self.observable.try_set_state(|mut state| {
            self.save_preference(INSTANT_ACTIVATION_KEY, serde_json::to_value(activation)?)
                .context("failed to save the Instant Mode activation")?;
            state.instant_activation = activation;
            self.handle
                .app_state()
                .keyboard()
                .set_instant_activation(activation, state.instant_mode_modifier);
            Ok(state)
        })
    }

    pub fn beta_updates_enabled(&self) -> bool {
        self.observable
            .get_state()
            .map(|state| state.beta_updates_enabled)
            .unwrap_or_else(|_| crate::app::updater::is_beta_build())
    }

    /// Writes only its own key, then checks again, so a beta on offer goes away when this is
    /// turned off and one appears when it's turned on.
    pub fn set_beta_updates_enabled(&self, enabled: bool) -> anyhow::Result<()> {
        self.observable.try_set_state(|mut state| {
            self.save_preference(BETA_UPDATES_ENABLED_KEY, enabled.into())
                .context("failed to save the beta updates preference")?;
            state.beta_updates_enabled = enabled;
            Ok(state)
        })?;
        self.handle.app_state().app_updater().check_after_change();
        Ok(())
    }

    pub fn load_settings_sidebar(&self) -> anyhow::Result<()> {
        let collapsed = Self::read_bool_setting(
            &self.handle,
            SETTINGS_SIDEBAR_COLLAPSED_KEY,
            AppSettingsState::default().is_settings_sidebar_collapsed,
        )?;
        self.observable.set_state(|state| AppSettingsState {
            is_settings_sidebar_collapsed: collapsed,
            ..state
        })
    }

    /// Writes only its own key: `update_state` would re-apply the Dock and menu bar on every click.
    pub fn toggle_settings_sidebar(&self) -> anyhow::Result<()> {
        self.observable.try_set_state(|mut state| {
            state.is_settings_sidebar_collapsed = !state.is_settings_sidebar_collapsed;
            let store = self
                .handle
                .store(APP_STATE_STORE_PATH)
                .context("failed to open app state store")?;
            store.set(
                SETTINGS_SIDEBAR_COLLAPSED_KEY,
                state.is_settings_sidebar_collapsed,
            );
            store.save().context("failed to save app state store")?;
            Ok(state)
        })
    }

    /// Reads whether first-run setup is done. The first launch that finds nothing stored decides,
    /// and stores it: repositories exist only on an install from before onboarding, and by the
    /// next launch a new install has them too, whether or not setup was finished.
    pub fn load_onboarding(&self, has_existing_install: bool) -> anyhow::Result<()> {
        let store = self
            .handle
            .store(APP_STATE_STORE_PATH)
            .context("failed to open app state store")?;
        let complete = match store.get(ONBOARDING_COMPLETE_KEY) {
            Some(value) => serde_json::from_value(value)
                .with_context(|| format!("failed to parse `{ONBOARDING_COMPLETE_KEY}`"))?,
            None => {
                store.set(ONBOARDING_COMPLETE_KEY, has_existing_install);
                store.save().context("failed to save app state store")?;
                has_existing_install
            }
        };
        self.observable.set_state(|state| AppSettingsState {
            is_onboarding_complete: complete,
            ..state
        })
    }

    pub fn is_onboarding_complete(&self) -> bool {
        self.observable
            .get_state()
            .is_ok_and(|state| state.is_onboarding_complete)
    }

    pub fn set_onboarding_complete(&self, complete: bool) -> anyhow::Result<()> {
        self.update_state(|state| {
            state.is_onboarding_complete = complete;
        })
    }

    fn update_state<F>(&self, update: F) -> anyhow::Result<()>
    where
        F: FnOnce(&mut AppSettingsState),
    {
        self.observable.try_set_state(|prev| {
            let mut state = prev;
            update(&mut state);
            self.save_state(&state)?;
            self.apply_state(&state)?;
            Ok(state)
        })?;
        Ok(())
    }

    fn apply_state(&self, state: &AppSettingsState) -> anyhow::Result<()> {
        self.apply_menu_bar_icon_visibility(state.show_menu_bar_icon)?;
        self.apply_dock_icon_visibility(state.show_dock_icon)?;
        Ok(())
    }

    fn apply_menu_bar_icon_visibility(&self, visible: bool) -> anyhow::Result<()> {
        if let Some(tray) = self.handle.tray_by_id(TRAY_ID) {
            tray.set_visible(visible)?;
        }

        Ok(())
    }

    fn apply_dock_icon_visibility(&self, visible: bool) -> anyhow::Result<()> {
        #[cfg(target_os = "macos")]
        self.handle.set_dock_visibility(visible)?;

        Ok(())
    }

    /// Restores what `save_state` wrote. Without it every launch starts from the defaults,
    /// and the next toggle saves those defaults over the other preferences.
    pub fn load_preferences(&self) -> anyhow::Result<()> {
        let defaults = AppSettingsState::default();
        let show_menu_bar_icon = Self::read_bool_setting(
            &self.handle,
            SHOW_MENU_BAR_ICON_KEY,
            defaults.show_menu_bar_icon,
        )?;
        let show_dock_icon =
            Self::read_bool_setting(&self.handle, SHOW_DOCK_ICON_KEY, defaults.show_dock_icon)?;
        let is_chord_panel_hidden_by_default = Self::read_bool_setting(
            &self.handle,
            HIDE_HINT_PANEL_BY_DEFAULT_KEY,
            defaults.is_chord_panel_hidden_by_default,
        )?;
        let store = self.handle.store(APP_STATE_STORE_PATH)?;
        let typing_sounds_enabled = store
            .get(TYPING_SOUNDS_ENABLED_KEY)
            .and_then(|value| value.as_bool())
            .unwrap_or(defaults.typing_sounds_enabled);
        let control_space_enabled = store
            .get(CONTROL_SPACE_ENABLED_KEY)
            .and_then(|value| value.as_bool())
            .unwrap_or(defaults.control_space_enabled);
        #[cfg(target_os = "macos")]
        self.handle
            .app_state()
            .keyboard()
            .set_control_space_enabled(control_space_enabled);
        let default_global_prefix_for_placeholders = store
            .get(DEFAULT_GLOBAL_PREFIX_FOR_PLACEHOLDERS_KEY)
            .and_then(|value| {
                value
                    .as_str()
                    .and_then(|value| parse_global_placeholder_prefix(value).ok())
            })
            .unwrap_or(DEFAULT_GLOBAL_PLACEHOLDER_PREFIX);
        // A name this version doesn't know, say from a newer one, falls back to the default.
        let instant_mode_modifier = store
            .get(INSTANT_MODE_MODIFIER_KEY)
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        let instant_activation: InstantActivation = store
            .get(INSTANT_ACTIVATION_KEY)
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        self.handle
            .app_state()
            .keyboard()
            .set_instant_activation(instant_activation, instant_mode_modifier);
        let beta_updates_enabled = store
            .get(BETA_UPDATES_ENABLED_KEY)
            .and_then(|value| value.as_bool())
            .unwrap_or(defaults.beta_updates_enabled);
        self.observable.set_state(|state| AppSettingsState {
            show_menu_bar_icon,
            show_dock_icon,
            is_chord_panel_hidden_by_default,
            typing_sounds_enabled,
            control_space_enabled,
            default_global_prefix_for_placeholders,
            instant_mode_modifier,
            instant_activation,
            beta_updates_enabled,
            ..state
        })
    }

    fn read_bool_setting(handle: &AppHandle, key: &str, default: bool) -> anyhow::Result<bool> {
        let store = handle
            .store(APP_STATE_STORE_PATH)
            .context("failed to open app state store")?;

        match store.get(key) {
            Some(value) => serde_json::from_value::<bool>(value)
                .with_context(|| format!("failed to parse app setting `{key}`")),
            None => Ok(default),
        }
    }

    fn save_state(&self, state: &AppSettingsState) -> anyhow::Result<()> {
        let store = self
            .handle
            .store(APP_STATE_STORE_PATH)
            .context("failed to open app state store")?;

        store.set(SHOW_MENU_BAR_ICON_KEY, state.show_menu_bar_icon);
        store.set(SHOW_DOCK_ICON_KEY, state.show_dock_icon);
        store.set(
            HIDE_HINT_PANEL_BY_DEFAULT_KEY,
            state.is_chord_panel_hidden_by_default,
        );
        store.set(ONBOARDING_COMPLETE_KEY, state.is_onboarding_complete);
        store.save().context("failed to save app state store")?;

        Ok(())
    }
}

fn cli_executable() -> anyhow::Result<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    {
        crate::dev_runtime::cli_executable()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(std::env::current_exe()?)
    }
}

const SHOW_MENU_BAR_ICON_KEY: &str = "showMenuBarIcon";
const SHOW_DOCK_ICON_KEY: &str = "showDockIcon";
// Keeps the Hint Panel's former name: this key is already saved on existing installs.
const HIDE_HINT_PANEL_BY_DEFAULT_KEY: &str = "hideGuideByDefault";
const TYPING_SOUNDS_ENABLED_KEY: &str = "typingSoundsEnabled";
const CONTROL_SPACE_ENABLED_KEY: &str = "controlSpaceEnabled";
const ONBOARDING_COMPLETE_KEY: &str = "onboardingComplete";
const SETTINGS_SIDEBAR_COLLAPSED_KEY: &str = "settingsSidebarCollapsed";
const DEFAULT_GLOBAL_PREFIX_FOR_PLACEHOLDERS_KEY: &str = "defaultGlobalPrefixForPlaceholders";
const INSTANT_MODE_MODIFIER_KEY: &str = "instantModeModifier";
const INSTANT_ACTIVATION_KEY: &str = "instantActivation";
const BETA_UPDATES_ENABLED_KEY: &str = "betaUpdatesEnabled";
const ACTIVATION_KEYS_KEY: &str = "activationKeys";
const CAPS_ACTIVATION_KEY: &str = "capsActivation";

fn saved_activation_keys(value: Option<serde_json::Value>) -> ActivationKeys {
    match value.map(serde_json::from_value).transpose() {
        Ok(keys) => keys.unwrap_or_default(),
        Err(error) => {
            log::warn!("Invalid saved activation keys, using Caps Lock and Space: {error}");
            ActivationKeys::default()
        }
    }
}

#[cfg(test)]
mod activation_keys_tests {
    use super::*;
    use serde_json::{json, to_value};

    #[test]
    fn missing_and_invalid_stored_bindings_preserve_the_default_pair() {
        for value in [
            None,
            Some(json!(null)),
            Some(json!({"leader":"AltLeft", "push":"AltLeft"})),
            Some(json!({"leader":"Unidentified", "push":"Space"})),
            Some(json!({"leader":null, "push":"fn"})),
        ] {
            assert_eq!(saved_activation_keys(value), ActivationKeys::default());
        }
    }

    #[test]
    fn stored_bindings_round_trip_with_and_without_a_leader() {
        for keys in [
            ActivationKeys::parse(Some("ControlRight"), "KeyT").unwrap(),
            ActivationKeys::parse(None, "NumpadEnter").unwrap(),
        ] {
            assert_eq!(saved_activation_keys(Some(to_value(keys).unwrap())), keys);
        }
    }
}
