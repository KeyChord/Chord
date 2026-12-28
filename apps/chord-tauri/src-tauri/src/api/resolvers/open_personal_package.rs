use crate::api::{ApiImpl, AppError, AppResult};
use crate::app::AppHandleExt;
use tauri_plugin_opener::OpenerExt;

/// Opens `~/.chord/packages` in Finder.
pub async fn open_personal_package(api: ApiImpl) -> AppResult<()> {
    let handle = api.handle()?;
    let personal = &handle.app_state().chord_package_manager().registry.personal;
    let path = personal.packages_dir().map_err(AppError::detailed)?;
    handle
        .opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|error| AppError::Message(error.to_string()))
}
