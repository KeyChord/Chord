use crate::app::chord_mode_manager::{ChordModeManager, ChordModeManagerProvider};
use crate::app::chord_package_manager::git::with_repos_store;
use crate::app::chord_package_manager::{ChordPackageManager, ChordPackageManagerProvider};
use crate::app::chord_package_store::{ChordPackageStore, ChordPackageStoreProvider};
use crate::app::chord_runner::{ChordActionTaskRunner, ChordActionTaskRunnerProvider};
use crate::app::controller::{AppController, AppControllerProvider};
use crate::app::desktop_app::{DesktopAppManager, DesktopAppManagerProvider};
use crate::app::dev_lockfile_detector::{DevLockfileDetector, DevLockfileDetectorProvider};
use crate::app::frontmost::{AppFrontmost, AppFrontmostProvider};
use crate::app::global_hotkey_store::{GlobalHotkeyStore, GlobalHotkeyStoreProvider};
use crate::app::keyboard::{AppKeyboard, AppKeyboardProvider};
use crate::app::permissions::{AppPermissions, AppPermissionsProvider};
use crate::app::placeholder_chord_store::{PlaceholderChordStore, PlaceholderChordStoreProvider};
use crate::app::settings::{AppSettings, AppSettingsProvider};
use crate::app::updater::{AppUpdater, AppUpdaterProvider};
use crate::app::{AppHandleExt, AppSingleton};
use crate::state::{
    AppModeObservable, AppPermissionsObservable, AppSettingsObservable, AppUpdateObservable,
    ChordExecutionObservable, ChordInputObservable, ChordMacrosObservable,
    ChordPackageManagerObservable, ChordPanelObservable, DesktopAppManagerObservable,
    FrontmostObservable, GitReposObservable, HintPanelObservable, Observable,
};
use crate::tauri_app;
use anyhow::Result;
use tauri::AppHandle;

pub fn setup(app: &mut tauri::App) -> Result<()> {
    let handle = app.handle().clone();

    let app_mode_observable = AppModeObservable::new(app)?;
    let app_permissions_observable = AppPermissionsObservable::new(app)?;
    let app_settings_observable = AppSettingsObservable::new(app)?;
    let app_update_observable = AppUpdateObservable::new(app)?;
    let chord_input_observable = ChordInputObservable::new(app)?;
    let chord_execution_observable = ChordExecutionObservable::new(app)?;
    let chord_macros_observable = ChordMacrosObservable::new(app)?;
    let chord_panel_observable = ChordPanelObservable::new(app)?;
    let desktop_app_manager_observable = DesktopAppManagerObservable::new(app)?;
    let chord_package_manager_observable = ChordPackageManagerObservable::new(app)?;
    let git_repos_observable = GitReposObservable::new(app)?;
    let frontmost_observable = FrontmostObservable::new(app)?;
    crate::app::chord_mode_manager::feed_hint_panel(
        &handle,
        HintPanelObservable::new(app)?,
        &frontmost_observable,
        &chord_package_manager_observable,
    )?;
    crate::app::desktop_app::load_package_apps_metadata(
        &handle,
        &chord_package_manager_observable,
    )?;

    let managed = Managed {
        handle: handle.clone(),
        init_fns: Vec::new(),
    };

    managed
        .add(
            ChordModeManagerProvider {
                handle: handle.clone(),
                chord_input_observable,
                chord_execution_observable,
                chord_macros_observable,
                chord_panel_observable,
            }
            .provide::<ChordModeManager>(),
        )
        .add(
            ChordPackageManagerProvider {
                handle: handle.clone(),
                chord_package_manager_observable,
                git_repos_observable,
            }
            .provide::<ChordPackageManager>(),
        )
        .add(
            ChordPackageStoreProvider {
                handle: handle.clone(),
            }
            .provide::<ChordPackageStore>(),
        )
        .add(
            AppUpdaterProvider {
                handle: handle.clone(),
                app_update_observable,
            }
            .provide::<AppUpdater>(),
        )
        .add(
            ChordActionTaskRunnerProvider {
                handle: handle.clone(),
            }
            .provide::<ChordActionTaskRunner>(),
        )
        .add(
            DesktopAppManagerProvider {
                handle: handle.clone(),
                desktop_app_manager_observable,
            }
            .provide::<DesktopAppManager>(),
        )
        .add(
            DevLockfileDetectorProvider {
                handle: handle.clone(),
            }
            .provide::<DevLockfileDetector>(),
        )
        .add(
            AppFrontmostProvider {
                handle: handle.clone(),
                frontmost_observable,
            }
            .provide::<AppFrontmost>(),
        )
        .add(
            GlobalHotkeyStoreProvider {
                handle: handle.clone(),
            }
            .provide::<GlobalHotkeyStore>(),
        )
        .add(
            AppControllerProvider {
                handle: handle.clone(),
                app_mode_observable,
            }
            .provide::<AppController>(),
        )
        .add(
            AppPermissionsProvider {
                handle: handle.clone(),
                app_permissions_observable,
            }
            .provide::<AppPermissions>(),
        )
        .add(
            PlaceholderChordStoreProvider {
                handle: handle.clone(),
            }
            .provide::<PlaceholderChordStore>(),
        )
        .add(
            AppSettingsProvider {
                handle: handle.clone(),
                app_settings_observable,
            }
            .provide::<AppSettings>(),
        )
        // Restore the activation keys before the supervisor can register an input handler.
        .add(
            AppKeyboardProvider {
                handle: handle.clone(),
            }
            .provide::<AppKeyboard>(),
        )
        .init()?;

    tauri_app::scripting::init(handle.clone());

    log::info!("Loading permissions synchronously to register input handlers immediately");
    let state = handle.app_state();
    if let Err(e) = tauri::async_runtime::block_on(state.permissions().load()) {
        log::error!("Failed to load permissions: {e}");
    }

    #[cfg(target_os = "macos")]
    if let Err(e) = state.chord_mode_manager().panel.preload() {
        log::error!("Failed to preload chorder UI: {e}");
    }

    let packages_handle = handle.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = load_chord_packages(packages_handle.clone()).await {
            log::error!("Failed to load chord packages: {error:#}");
        }
        tauri_app::scripting::mark_chord_packages_ready(&packages_handle);
        check_package_updates(packages_handle).await;
    });

    if let Err(error) = tauri_app::tray::create_tray(handle.clone()) {
        log::error!("Failed to create tray: {error:#}");
    }
    let settings = state.settings();
    settings.apply_all()?;

    state.app_updater().start();

    log::debug!("finished setup()");

    Ok(())
}

async fn load_chord_packages(handle: AppHandle) -> anyhow::Result<()> {
    let state = handle.app_state();
    let manager = state.chord_package_manager();
    // The installed chords work right away; downloading new built-in packages can take a while.
    let loaded = manager.reload_all().await;
    if let Err(error) = &loaded {
        log::error!("Failed to load the installed packages: {error:#}");
    }
    let has_packages = !manager.registry.git.git_repos_store.repos()?.is_empty();
    if has_packages {
        tauri_app::scripting::mark_chord_packages_ready(&handle);
    }
    let arrived = std::sync::Arc::new(tokio::sync::Notify::new());
    let on_install = {
        let arrived = arrived.clone();
        move || arrived.notify_one()
    };
    let mut install = std::pin::pin!(with_repos_store(&handle, move |store| {
        Ok(store.reconcile_default_repos(&on_install))
    }));
    let (changed, installed) = loop {
        tokio::select! {
            biased;
            done = &mut install => break done?,
            // Their chords work without waiting for the slowest download. Packages that arrive
            // during a reload share the next one.
            () = arrived.notified() => {
                if let Err(error) = manager.reload_all().await {
                    log::error!("Failed to load new built-in packages: {error:#}");
                }
            }
        }
    };
    if let Err(error) = installed {
        // Offline, say: the next launch tries again.
        log::error!("Failed to install every built-in package: {error:#}");
    }
    if changed {
        manager.reload_all().await?;
    }
    Ok(())
}

/// Installs packages' new releases at launch and every hour. GitHub can't tell Chord about a
/// push, so it asks; each check only lists each repository's release branches.
async fn check_package_updates(handle: AppHandle) {
    const CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60 * 60);
    loop {
        let state = handle.app_state();
        if let Err(error) = state.chord_package_manager().update_packages().await {
            log::warn!("Couldn't update packages: {error:#}");
        }
        tokio::time::sleep(CHECK_INTERVAL).await;
    }
}

struct Managed {
    pub handle: AppHandle,
    init_fns: Vec<Box<dyn FnOnce() -> Result<()>>>,
}

impl Managed {
    fn add<T: AppSingleton>(mut self, value: T) -> Self {
        use tauri::Manager;
        self.handle.manage(value);

        let handle = self.handle.clone();
        self.init_fns.push(Box::new(move || {
            let state = Manager::state::<T>(&handle);
            state.init()
        }));

        self
    }

    fn init(self) -> Result<()> {
        for init_fn in self.init_fns {
            init_fn()?;
        }
        Ok(())
    }
}
