use crate::app::AppHandleExt;
use crate::app::chord_package_manager::chords_file_app_id;
#[cfg(target_os = "macos")]
use crate::app::desktop_app::app_path;
use crate::app::desktop_app::find_apps_metadata;
use crate::state::{
    ChordPackageManagerObservable, ChordPackageManagerState, DesktopAppManagerObservable,
    DesktopAppManagerState, Observable,
};
use anyhow::Result;
#[cfg(target_os = "macos")]
use macos::init_macos_observers;
use nject::injectable;
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSRunningApplication, NSWorkspace, NSWorkspaceLaunchOptions};
#[cfg(target_os = "macos")]
use objc2_foundation::NSString;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Arc;
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};
use tauri::AppHandle;

#[injectable]
pub struct DesktopAppManager {
    observable: DesktopAppManagerObservable,
    handle: AppHandle,

    /// Held for a whole lookup, so the next one sees what it found.
    #[inject(Mutex::new(()))]
    metadata_lookup: Mutex<()>,
}

/// Loads the name and icon of each app that a package has chords for, whenever packages load.
pub fn load_package_apps_metadata(
    handle: &AppHandle,
    packages: &ChordPackageManagerObservable,
) -> Result<()> {
    let handle = handle.clone();
    packages.subscribe(Arc::new(
        move |_: &ChordPackageManagerState, state: &ChordPackageManagerState| {
            let app_ids = state
                .packages
                .iter()
                .flat_map(|package| &package.chords_files)
                .filter_map(|pathslug| chords_file_app_id(pathslug))
                .collect();
            handle
                .app_state()
                .desktop_app_manager()
                .load_apps_metadata(app_ids);
        },
    ))?;
    Ok(())
}

impl DesktopAppManager {
    /// Finds the names and icons of these apps in the background, for Settings to show. Those
    /// already found stay as they are; an app that isn't installed is looked for again next time.
    pub fn load_apps_metadata(&self, app_ids: BTreeSet<String>) {
        let handle = self.handle.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let manager = handle.app_state().desktop_app_manager();
            if let Err(error) = manager.publish_apps_metadata(app_ids) {
                log::error!("Failed to load the names and icons of apps: {error:#}");
            }
        });
    }

    fn publish_apps_metadata(&self, mut app_ids: BTreeSet<String>) -> Result<()> {
        let _lookup = self.metadata_lookup.lock();
        let known = self.observable.get_state()?.apps_metadata;
        app_ids.retain(|app_id| !known.contains_key(app_id));
        if app_ids.is_empty() {
            return Ok(());
        }
        // Outside the update: AppKit may need the main thread, which may be waiting for the
        // update's lock.
        let found = find_apps_metadata(&app_ids);
        if found.is_empty() {
            return Ok(());
        }
        self.observable.set_state(|mut state| {
            state
                .apps_metadata
                .extend(found.into_iter().map(|app| (app.bundle_id.clone(), app)));
            state
        })
    }

    #[cfg(target_os = "macos")]
    pub fn relaunch_app(&self, bundle_id: &str) -> Result<()> {
        anyhow::ensure!(
            app_path(bundle_id).is_some(),
            "Chord can't find {bundle_id} to open it again"
        );

        let app_id = bundle_id;
        let bundle_id = NSString::from_str(bundle_id);
        let running_apps =
            NSRunningApplication::runningApplicationsWithBundleIdentifier(&bundle_id);

        for app in running_apps.iter() {
            app.terminate();
        }

        // NSRunningApplication::terminate is async, so give the app a brief window to exit
        // before asking LaunchServices to start it again.
        let deadline = Instant::now() + Duration::from_secs(2);
        let quit = loop {
            let still_running =
                NSRunningApplication::runningApplicationsWithBundleIdentifier(&bundle_id);
            if still_running.is_empty() {
                break true;
            }
            if Instant::now() >= deadline {
                break false;
            }

            std::thread::sleep(Duration::from_millis(50));
        };
        // An app that is still running, say to ask about unsaved changes, keeps its mark and only
        // comes to the front. Cleared before launching, as the package may mark the app again when
        // it launches.
        if quit {
            self.set_app_needs_relaunch(app_id, false)?;
        }

        let workspace = NSWorkspace::sharedWorkspace();
        #[allow(deprecated)]
        let launched = workspace
            .launchAppWithBundleIdentifier_options_additionalEventParamDescriptor_launchIdentifier(
                &bundle_id,
                NSWorkspaceLaunchOptions::Default,
                None,
                None,
            );

        if !launched {
            anyhow::bail!("failed to relaunch app with bundle id {}", bundle_id);
        }

        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    pub fn relaunch_app(&self, app_id: &str) -> Result<()> {
        crate::desktop_platform::relaunch_app(app_id)
    }

    pub fn set_app_needs_relaunch(&self, bundle_id: &str, needs_relaunch: bool) -> Result<()> {
        if needs_relaunch {
            self.load_apps_metadata(BTreeSet::from([bundle_id.to_string()]));
        }
        self.observable.set_state(|prev| {
            let bundle_id = bundle_id.to_string();
            let mut apps_needing_relaunch = prev.apps_needing_relaunch.clone();

            if needs_relaunch {
                if !apps_needing_relaunch.contains(&bundle_id) {
                    apps_needing_relaunch.push(bundle_id);
                }
            } else {
                apps_needing_relaunch.retain(|id| id != &bundle_id);
            }
            DesktopAppManagerState {
                apps_needing_relaunch,
                ..prev
            }
        })?;
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservedApp {
    pub pid: i32,
    /// The app ID: a bundle ID, or the ID of a bare executable (see `app_identity.rs`). The
    /// field keeps its name for the `onAppLaunch`/`onAppTerminate` payload.
    pub bundle_id: String,
}

pub fn init_app_lifecycle(handle: AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let observer_handle = handle.clone();
        if let Err(error) = handle.run_on_main_thread(move || init_macos_observers(observer_handle))
        {
            log::error!("Failed to initialize app lifecycle observers: {error}");
        }
    }
    #[cfg(not(target_os = "macos"))]
    portable_lifecycle(handle);
}

#[cfg(not(target_os = "macos"))]
fn portable_lifecycle(handle: AppHandle) {
    use crate::app::desktop_app::AppIdentity;
    use std::collections::HashMap;
    use std::sync::OnceLock;

    // Every package load asks for this, and one thread serves all packages.
    static STARTED: OnceLock<()> = OnceLock::new();
    if STARTED.set(()).is_err() {
        return;
    }
    if let Err(error) = std::thread::Builder::new()
        .name("chord-lifecycle".into())
        .spawn(move || {
            let mut previous = HashMap::<u32, String>::new();
            let mut initialized = false;
            loop {
                let mut current = HashMap::new();
                for process in crate::desktop_platform::processes() {
                    if process.pid == std::process::id() {
                        continue;
                    }
                    if let Some(id) = AppIdentity::from_process(&process).resolve(&handle) {
                        current.insert(process.pid, id);
                    }
                }
                for (pid, app_id) in &previous {
                    if !current.contains_key(pid) {
                        dispatch_app_terminate(ObservedApp {
                            pid: *pid as i32,
                            bundle_id: app_id.clone(),
                        });
                    }
                }
                if initialized {
                    for (pid, app_id) in &current {
                        if !previous.contains_key(pid) {
                            dispatch_app_launch(ObservedApp {
                                pid: *pid as i32,
                                bundle_id: app_id.clone(),
                            });
                        }
                    }
                }
                previous = current;
                initialized = true;
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        })
    {
        log::warn!("Could not start desktop application tracking: {error}");
    }
}

pub fn dispatch_app_launch(app: ObservedApp) {
    crate::bun_js::lifecycle::dispatch_app_launch(app);
}

pub fn dispatch_app_terminate(app: ObservedApp) {
    crate::bun_js::lifecycle::dispatch_app_terminate(app);
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{ObservedApp, dispatch_app_launch, dispatch_app_terminate};
    use crate::app::desktop_app::AppIdentity;
    use block2::RcBlock;
    use core::ptr::NonNull;
    use objc2::MainThreadMarker;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{
        NSRunningApplication, NSWorkspace, NSWorkspaceApplicationKey,
        NSWorkspaceDidLaunchApplicationNotification,
        NSWorkspaceDidTerminateApplicationNotification,
    };
    use objc2_foundation::NSNotification;
    use std::sync::OnceLock;
    use tauri::AppHandle;

    static OBSERVERS_INITIALIZED: OnceLock<()> = OnceLock::new();

    pub fn init_macos_observers(handle: AppHandle) {
        if OBSERVERS_INITIALIZED.set(()).is_err() {
            return;
        }

        let _main_thread = MainThreadMarker::new()
            .expect("app lifecycle observers must initialize on the main thread");

        let workspace = NSWorkspace::sharedWorkspace();
        let center = workspace.notificationCenter();

        let launch_handle = handle.clone();
        let launch_block = Box::leak(Box::new(RcBlock::new(move |notification| {
            if let Some(app) = observed_app_from_notification(&launch_handle, notification) {
                dispatch_app_launch(app);
            }
        })));
        let terminate_block = Box::leak(Box::new(RcBlock::new(move |notification| {
            if let Some(app) = observed_app_from_notification(&handle, notification) {
                dispatch_app_terminate(app);
            }
        })));

        let launch_observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceDidLaunchApplicationNotification),
                None::<&AnyObject>,
                None,
                launch_block,
            )
        };
        let terminate_observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceDidTerminateApplicationNotification),
                None::<&AnyObject>,
                None,
                terminate_block,
            )
        };

        let _ = Box::leak(Box::new(launch_observer));
        let _ = Box::leak(Box::new(terminate_observer));
    }

    fn observed_app_from_notification(
        handle: &AppHandle,
        notification: NonNull<NSNotification>,
    ) -> Option<ObservedApp> {
        let notification = unsafe { notification.as_ref() };

        let Some(user_info) = notification.userInfo() else {
            return None;
        };

        let application_key = unsafe { NSWorkspaceApplicationKey };
        let Some(app_obj) = user_info.objectForKey(application_key) else {
            return None;
        };

        let Ok(app) = app_obj.downcast::<NSRunningApplication>() else {
            return None;
        };

        let pid = app.processIdentifier();
        if pid <= 0 {
            return None;
        }

        Some(ObservedApp {
            pid,
            bundle_id: AppIdentity::of(&app).resolve(handle)?,
        })
    }
}
