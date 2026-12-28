use crate::app::AppHandleExt;
use crate::app::settings::settings_ui::SettingsUi;
use crate::json_store::{JsonStore, JsonStoreExt};
use crate::models::{
    ActivationKeys, CapsActivation, InstantModeModifier, parse_global_placeholder_prefix,
};
use crate::startup::APP_STATE_STORE_PATH;
use crate::state::{AppSettingsObservable, AppSettingsState, Observable};
use crate::tray::TRAY_ID;
use nject::injectable;
use serde::Serialize;
use std::sync::Arc;
use tauri::AppHandle;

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

    fn store(&self) -> anyhow::Result<Arc<JsonStore>> {
        self.handle.json_store(APP_STATE_STORE_PATH)
    }

    /// Saves one setting, then applies and publishes it. Each is saved on its own, so changing one
    /// never writes another back, and one that can't be saved doesn't change. Other changes wait
    /// while `apply` runs, so work for the main thread comes after this returns.
    fn change(
        &self,
        key: &str,
        value: impl Serialize,
        apply: impl FnOnce(&mut AppSettingsState),
    ) -> anyhow::Result<()> {
        self.observable.try_set_state(|mut state| {
            self.store()?.set(key, value)?;
            apply(&mut state);
            Ok(state)
        })
    }

    fn toggle(
        &self,
        key: &str,
        field: impl FnOnce(&mut AppSettingsState) -> &mut bool,
    ) -> anyhow::Result<()> {
        self.observable.try_set_state(|mut state| {
            let field = field(&mut state);
            *field = !*field;
            self.store()?.set(key, *field)?;
            Ok(state)
        })
    }

    /// Restores every saved setting. One that is missing, or that this version can't read, keeps
    /// its default.
    pub(super) fn load(&self) -> anyhow::Result<()> {
        let store = self.store()?;
        let defaults = AppSettingsState::default();
        let saved = |key: &str, default: bool| store.read(key).unwrap_or(default);
        let activation_keys = store.read(ACTIVATION_KEYS_KEY).unwrap_or_default();
        let caps_activation = store
            .read::<CapsActivation>(CAPS_ACTIVATION_KEY)
            .filter(|saved| CapsActivation::WINDOW_MS.contains(&saved.window_ms))
            .unwrap_or_default();
        let control_space_enabled =
            saved(CONTROL_SPACE_ENABLED_KEY, defaults.control_space_enabled);
        let instant_mode_modifier = store.read(INSTANT_MODE_MODIFIER_KEY).unwrap_or_default();
        let keyboard = self.handle.app_state().keyboard();
        keyboard.set_activation_keys(activation_keys);
        keyboard.set_caps_activation(caps_activation);
        keyboard.set_instant_mode_modifier(instant_mode_modifier);
        #[cfg(target_os = "macos")]
        keyboard.set_control_space_enabled(control_space_enabled);
        self.observable.set_state(|state| AppSettingsState {
            show_menu_bar_icon: saved(SHOW_MENU_BAR_ICON_KEY, defaults.show_menu_bar_icon),
            show_dock_icon: saved(SHOW_DOCK_ICON_KEY, defaults.show_dock_icon),
            is_chord_panel_hidden_by_default: saved(
                HIDE_HINT_PANEL_BY_DEFAULT_KEY,
                defaults.is_chord_panel_hidden_by_default,
            ),
            typing_sounds_enabled: saved(TYPING_SOUNDS_ENABLED_KEY, defaults.typing_sounds_enabled),
            control_space_enabled,
            is_settings_sidebar_collapsed: saved(
                SETTINGS_SIDEBAR_COLLAPSED_KEY,
                defaults.is_settings_sidebar_collapsed,
            ),
            default_global_prefix_for_placeholders: store
                .read::<String>(DEFAULT_GLOBAL_PREFIX_FOR_PLACEHOLDERS_KEY)
                .and_then(|value| parse_global_placeholder_prefix(&value).ok())
                .unwrap_or(defaults.default_global_prefix_for_placeholders),
            activation_keys,
            caps_activation,
            instant_mode_modifier,
            beta_updates_enabled: saved(BETA_UPDATES_ENABLED_KEY, defaults.beta_updates_enabled),
            ..state
        })
    }

    pub fn set_activation_keys(&self, leader: &str, push: &str) -> anyhow::Result<()> {
        let keys = ActivationKeys::parse(leader, push)?;
        self.change(ACTIVATION_KEYS_KEY, keys, |state| {
            self.handle.app_state().keyboard().set_activation_keys(keys);
            state.activation_keys = keys;
        })?;
        #[cfg(target_os = "macos")]
        if let Err(error) = self.handle.app_state().app_updater().refresh_tray() {
            log::warn!("Could not refresh activation keys in the tray menu: {error:#}");
        }
        Ok(())
    }

    pub fn set_caps_activation(&self, activation: CapsActivation) -> anyhow::Result<()> {
        self.change(CAPS_ACTIVATION_KEY, activation, |state| {
            self.handle
                .app_state()
                .keyboard()
                .set_caps_activation(activation);
            state.caps_activation = activation;
        })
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

    fn cli_executable(&self) -> anyhow::Result<std::path::PathBuf> {
        #[cfg(target_os = "macos")]
        {
            crate::dev_runtime::cli_executable()
        }
        #[cfg(target_os = "linux")]
        {
            Ok(super::cli::installed_executable(
                std::env::current_exe()?,
                &tauri::Manager::env(&self.handle),
            ))
        }
        #[cfg(windows)]
        {
            Ok(std::env::current_exe()?)
        }
    }

    pub fn refresh_cli_installation(&self) -> anyhow::Result<()> {
        let executable = self.cli_executable()?;
        self.observable.try_set_state(|mut state| {
            state.is_cli_installed =
                super::cli::is_installed(&self.cli_destination(&state.cli_command)?, &executable)?;
            Ok(state)
        })
    }

    pub fn install_cli(&self) -> anyhow::Result<()> {
        let state = self.observable.get_state()?;
        let destination = self.cli_destination(&state.cli_command)?;
        super::cli::install(&self.cli_executable()?, &destination)?;
        self.refresh_cli_installation()
    }

    /// Shows or hides the menu bar and Dock icons as saved. Both may wait for the main thread.
    pub fn apply_all(&self) -> anyhow::Result<()> {
        let state = self.observable.get_state()?;
        if let Some(tray) = self.handle.tray_by_id(TRAY_ID) {
            tray.set_visible(state.show_menu_bar_icon)?;
        }
        #[cfg(target_os = "macos")]
        self.handle.set_dock_visibility(state.show_dock_icon)?;
        Ok(())
    }

    pub fn toggle_menu_bar_icon(&self) -> anyhow::Result<()> {
        self.toggle(SHOW_MENU_BAR_ICON_KEY, |state| {
            &mut state.show_menu_bar_icon
        })?;
        self.apply_all()
    }

    pub fn toggle_dock_icon(&self) -> anyhow::Result<()> {
        self.toggle(SHOW_DOCK_ICON_KEY, |state| &mut state.show_dock_icon)?;
        self.apply_all()
    }

    pub fn toggle_hide_hint_panel_by_default(&self) -> anyhow::Result<()> {
        self.toggle(HIDE_HINT_PANEL_BY_DEFAULT_KEY, |state| {
            &mut state.is_chord_panel_hidden_by_default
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
        self.change(TYPING_SOUNDS_ENABLED_KEY, enabled, |state| {
            state.typing_sounds_enabled = enabled;
        })
    }

    pub fn set_control_space_enabled(&self, enabled: bool) -> anyhow::Result<()> {
        self.change(CONTROL_SPACE_ENABLED_KEY, enabled, |state| {
            #[cfg(target_os = "macos")]
            self.handle
                .app_state()
                .keyboard()
                .set_control_space_enabled(enabled);
            state.control_space_enabled = enabled;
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
        self.change(
            DEFAULT_GLOBAL_PREFIX_FOR_PLACEHOLDERS_KEY,
            symbol,
            |state| {
                state.default_global_prefix_for_placeholders = symbol;
            },
        )
    }

    /// The key held for Instant Mode; see `InstantModeModifier`.
    pub fn instant_mode_modifier(&self) -> InstantModeModifier {
        self.observable
            .get_state()
            .map(|state| state.instant_mode_modifier)
            .unwrap_or_default()
    }

    /// Takes effect from the next chord.
    pub fn set_instant_mode_modifier(&self, modifier: InstantModeModifier) -> anyhow::Result<()> {
        self.change(INSTANT_MODE_MODIFIER_KEY, modifier, |state| {
            self.handle
                .app_state()
                .keyboard()
                .set_instant_mode_modifier(modifier);
            state.instant_mode_modifier = modifier;
        })
    }

    pub fn beta_updates_enabled(&self) -> bool {
        self.observable
            .get_state()
            .map(|state| state.beta_updates_enabled)
            .unwrap_or_else(|_| crate::app::updater::is_beta_build())
    }

    /// Checks again right away, so a beta on offer goes away when this is turned off and one
    /// appears when it's turned on.
    pub fn set_beta_updates_enabled(&self, enabled: bool) -> anyhow::Result<()> {
        self.change(BETA_UPDATES_ENABLED_KEY, enabled, |state| {
            state.beta_updates_enabled = enabled;
        })?;
        self.handle.app_state().app_updater().check_after_change();
        Ok(())
    }

    /// Takes the state rather than toggling it, since Settings collapses the sidebar both from
    /// its button and by dragging its edge.
    pub fn set_settings_sidebar_collapsed(&self, collapsed: bool) -> anyhow::Result<()> {
        self.change(SETTINGS_SIDEBAR_COLLAPSED_KEY, collapsed, |state| {
            state.is_settings_sidebar_collapsed = collapsed;
        })
    }

    /// Reads whether first-run setup is done. The first launch that finds nothing stored decides,
    /// and stores it: repositories exist only on an install from before onboarding, and by the
    /// next launch a new install has them too, whether or not setup was finished.
    pub fn load_onboarding(&self, has_existing_install: bool) -> anyhow::Result<()> {
        let store = self.store()?;
        let complete = store.read(ONBOARDING_COMPLETE_KEY);
        if complete.is_none() {
            store.set(ONBOARDING_COMPLETE_KEY, has_existing_install)?;
        }
        self.observable.set_state(|state| AppSettingsState {
            is_onboarding_complete: complete.unwrap_or(has_existing_install),
            ..state
        })
    }

    pub fn is_onboarding_complete(&self) -> bool {
        self.observable
            .get_state()
            .is_ok_and(|state| state.is_onboarding_complete)
    }

    pub fn set_onboarding_complete(&self, complete: bool) -> anyhow::Result<()> {
        self.change(ONBOARDING_COMPLETE_KEY, complete, |state| {
            state.is_onboarding_complete = complete;
        })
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
const BETA_UPDATES_ENABLED_KEY: &str = "betaUpdatesEnabled";
const ACTIVATION_KEYS_KEY: &str = "activationKeys";
const CAPS_ACTIVATION_KEY: &str = "capsActivation";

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
            // Push alone, from the versions with a single Chord key.
            Some(json!({"leader":null, "push":"MetaRight"})),
        ] {
            let keys: Option<ActivationKeys> =
                value.and_then(|value| serde_json::from_value(value).ok());
            assert_eq!(
                keys.unwrap_or_default(),
                ActivationKeys::default(),
                "falls back to Caps Lock and Space"
            );
        }
    }

    #[test]
    fn stored_bindings_round_trip() {
        for keys in [
            ActivationKeys::parse("ControlRight", "KeyT").unwrap(),
            ActivationKeys::parse("CapsLock", "NumpadEnter").unwrap(),
        ] {
            let saved = serde_json::from_value::<ActivationKeys>(to_value(keys).unwrap());
            assert_eq!(saved.unwrap(), keys);
        }
    }
}
