use crate::api::{ApiImpl, AppError, AppResult};
use crate::app::desktop_app::app_icon;

pub async fn get_app_icon(_api: ApiImpl, bundle_id: String) -> AppResult<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || app_icon(&bundle_id))
        .await
        .map_err(|error| AppError::Message(error.to_string()))
}
