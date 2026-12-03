#[cfg(target_os = "macos")]
use crate::app::AppHandleExt;
use crate::app::settings::settings_ui::SettingsUi;
use crate::models::{
    DEFAULT_GLOBAL_PLACEHOLDER_PREFIX, InstantModeModifier, parse_global_placeholder_prefix,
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
            let store = self.handle.store(APP_STATE_STORE_PATH)?;
            let previous = store.get(TYPING_SOUNDS_ENABLED_KEY);
            store.set(TYPING_SOUNDS_ENABLED_KEY, enabled);
            if let Err(error) = store.save() {
                if let Some(previous) = previous {
                    store.set(TYPING_SOUNDS_ENABLED_KEY, previous);
                } else {
                    store.delete(TYPING_SOUNDS_ENABLED_KEY);
                }
                return Err(error).context("failed to save the typing sounds preference");
            }
            state.typing_sounds_enabled = enabled;
            Ok(state)
        })
    }

    pub fn set_control_space_enabled(&self, enabled: bool) -> anyhow::Result<()> {
        self.observable.try_set_state(|mut state| {
            let store = self.handle.store(APP_STATE_STORE_PATH)?;
            let previous = store.get(CONTROL_SPACE_ENABLED_KEY);
            store.set(CONTROL_SPACE_ENABLED_KEY, enabled);
            if let Err(error) = store.save() {
                if let Some(previous) = previous {
                    store.set(CONTROL_SPACE_ENABLED_KEY, previous);
                } else {
                    store.delete(CONTROL_SPACE_ENABLED_KEY);
                }
                return Err(error).context("failed to save the Control+Space preference");
            }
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
            let store = self.handle.store(APP_STATE_STORE_PATH)?;
            let key = DEFAULT_GLOBAL_PREFIX_FOR_PLACEHOLDERS_KEY;
            let previous = store.get(key);
            store.set(key, symbol.to_string());
            if let Err(error) = store.save() {
                if let Some(previous) = previous {
                    store.set(key, previous);
                } else {
                    store.delete(key);
                }
                return Err(error).context("failed to save the default global prefix");
            }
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
            let store = self.handle.store(APP_STATE_STORE_PATH)?;
            let key = INSTANT_MODE_MODIFIER_KEY;
            let previous = store.get(key);
            store.set(key, serde_json::to_value(modifier)?);
            if let Err(error) = store.save() {
                if let Some(previous) = previous {
                    store.set(key, previous);
                } else {
                    store.delete(key);
                }
                return Err(error).context("failed to save the Instant Mode key");
            }
            state.instant_mode_modifier = modifier;
            Ok(state)
        })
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
        self.observable.set_state(|state| AppSettingsState {
            show_menu_bar_icon,
            show_dock_icon,
            is_chord_panel_hidden_by_default,
            typing_sounds_enabled,
            control_space_enabled,
            default_global_prefix_for_placeholders,
            instant_mode_modifier,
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
