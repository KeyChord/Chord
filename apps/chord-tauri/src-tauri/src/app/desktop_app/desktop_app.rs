use typeshare::typeshare;

#[derive(Debug)]
#[typeshare]
#[taurpc::ipc_type]
#[serde(rename_all = "camelCase")]
pub struct DesktopAppMetadata {
    pub bundle_id: String,
    pub display_name: Option<String>,
    pub icon_data_url: Option<String>,
}

#[cfg(target_os = "macos")]
pub use macos::{app_path, find_apps_metadata};

/// The names and icons of the apps with these IDs, leaving out those this computer doesn't have.
#[cfg(not(target_os = "macos"))]
pub fn find_apps_metadata(app_ids: &std::collections::BTreeSet<String>) -> Vec<DesktopAppMetadata> {
    crate::desktop_platform::installed_apps()
        .into_iter()
        .filter(|app| app_ids.contains(&app.bundle_id))
        .map(|app| DesktopAppMetadata {
            icon_data_url: crate::desktop_platform::app_icon(&app.bundle_id),
            bundle_id: app.bundle_id,
            display_name: Some(app.name),
        })
        .collect()
}

#[cfg(target_os = "macos")]
mod macos {
    use super::DesktopAppMetadata;
    use crate::app::desktop_app::installed_apps::icon_data_url;
    use objc2::rc::autoreleasepool;
    use objc2_app_kit::{NSRunningApplication, NSWorkspace};
    use objc2_foundation::NSString;
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    /// Settings shows these icons at 20 points; this is twice that, for Retina displays.
    const ICON_PIXELS: f64 = 40.0;

    /// The names and icons of the apps with these IDs, leaving out those this Mac doesn't have.
    pub fn find_apps_metadata(app_ids: &BTreeSet<String>) -> Vec<DesktopAppMetadata> {
        app_ids
            .iter()
            .filter_map(|app_id| {
                autoreleasepool(|_| {
                    let path = app_path(app_id)?;
                    Some(DesktopAppMetadata {
                        bundle_id: app_id.clone(),
                        display_name: display_name(app_id, &path),
                        icon_data_url: icon_data_url(&path, ICON_PIXELS),
                    })
                })
            })
            .collect()
    }

    /// Where the app with this bundle ID is installed.
    pub fn app_path(bundle_id: &str) -> Option<PathBuf> {
        let url = NSWorkspace::sharedWorkspace()
            .URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))?;
        Some(PathBuf::from(url.path()?.to_string()))
    }

    fn display_name(bundle_id: &str, path: &Path) -> Option<String> {
        let running_apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(
            &NSString::from_str(bundle_id),
        );
        running_apps
            .iter()
            .find_map(|app| app.localizedName())
            .map(|name| name.to_string())
            .or_else(|| Some(path.file_stem()?.to_string_lossy().into_owned()))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn an_installed_app_has_a_name_and_icon_and_an_unknown_one_is_left_out() {
            let app_ids = ["com.apple.finder", "com.example.not-installed"]
                .map(str::to_owned)
                .into();
            let found = find_apps_metadata(&app_ids);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].bundle_id, "com.apple.finder");
            assert!(found[0].display_name.is_some());
            assert!(
                found[0]
                    .icon_data_url
                    .as_ref()
                    .is_some_and(|icon| icon.starts_with("data:image/png;base64,"))
            );
        }
    }
}
