use crate::api::{ApiImpl, AppError, AppResult};
use crate::app::AppHandleExt;

pub async fn relaunch_app(api: ApiImpl, bundle_id: String) -> AppResult<()> {
    let handle = api.handle()?;
    // Waits for the app to quit.
    tauri::async_runtime::spawn_blocking(move || {
        handle
            .app_state()
            .desktop_app_manager()
            .relaunch_app(&bundle_id)
    })
    .await
    .map_err(|error| AppError::Message(error.to_string()))??;
    Ok(())
}
