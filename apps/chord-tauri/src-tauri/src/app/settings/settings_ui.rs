use anyhow::Result;
use nject::injectable;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

#[cfg(target_os = "macos")]
use tauri::{
    LogicalPosition, TitleBarStyle,
    window::{Effect, EffectState, EffectsBuilder},
};

const CHORDS_PAGE: &str = "/settings/chords";

#[injectable]
pub struct SettingsUi {
    pub handle: AppHandle,
}

impl SettingsUi {
    pub fn get_or_create_window(&self) -> Result<WebviewWindow> {
        if let Some(window) = self.handle.get_webview_window("settings") {
            return Ok(window);
        }

        // 🔥 otherwise create it
        let window_builder = WebviewWindowBuilder::new(
            &self.handle,
            "settings",
            WebviewUrl::App("index.html".into()),
        )
        .title("Chord Settings")
        .inner_size(920.0, 760.0)
        .min_inner_size(760.0, 620.0)
        .visible(false)
        .focused(false)
        // The click that brings the window forward also presses what it lands on.
        .accept_first_mouse(true)
        .resizable(true)
        .center();

        #[cfg(target_os = "macos")]
        let window_builder = window_builder
            .transparent(true)
            .title_bar_style(TitleBarStyle::Overlay)
            .hidden_title(true)
            .traffic_light_position(LogicalPosition::new(18.0, 24.0))
            .effects(
                EffectsBuilder::new()
                    .effect(Effect::Sidebar)
                    .state(EffectState::FollowsWindowActiveState)
                    .build(),
            );

        let window = window_builder.build()?;

        // Chord keeps running once Settings closes, and the keyboard goes back to the app
        // that had it, so the next chord acts there and not on Chord with no window.
        #[cfg(target_os = "macos")]
        {
            let handle = self.handle.clone();
            window.on_window_event(move |event| {
                if let tauri::WindowEvent::Destroyed = event {
                    if let Err(error) = handle.hide() {
                        log::warn!("Failed to hand focus back after closing Settings: {error}");
                    }
                }
            });
        }

        Ok(window)
    }

    /// Closes the window, and with it the web content behind it, while Chord keeps
    /// running in the menu bar. Opening Settings again makes a new window.
    pub fn close(&self) -> Result<()> {
        if let Some(window) = self.handle.get_webview_window("settings") {
            window.close()?;
        }
        Ok(())
    }

    pub fn open(&self) -> Result<()> {
        let window = self.get_or_create_window()?;
        window.show()?;
        window.unminimize()?;
        window.set_focus()?;
        // Focusing the window alone can leave the app that launched Chord in the menu bar.
        #[cfg(target_os = "macos")]
        objc2_app_kit::NSRunningApplication::currentApplication()
            .activateWithOptions(objc2_app_kit::NSApplicationActivationOptions::ActivateAllWindows);
        Ok(())
    }

    pub fn open_chords(&self) -> Result<WebviewWindow> {
        let window = self.get_or_create_window()?;
        let current = window.url()?;
        // Navigating reloads the page, which would discard a chords file being edited there.
        if current.path().trim_end_matches('/') != CHORDS_PAGE {
            window.navigate(current.join(CHORDS_PAGE)?)?;
        }
        self.open()?;
        Ok(window)
    }

    #[allow(dead_code)]
    pub fn open_inspector(&self) -> Result<()> {
        let window = self.get_or_create_window()?;
        window.show()?;
        window.unminimize()?;
        window.set_focus()?;
        #[cfg(debug_assertions)]
        window.open_devtools();
        Ok(())
    }

    #[allow(dead_code)]
    pub fn hide(&self) -> Result<()> {
        let window = self.get_or_create_window()?;
        window.hide()?;
        Ok(())
    }
}
