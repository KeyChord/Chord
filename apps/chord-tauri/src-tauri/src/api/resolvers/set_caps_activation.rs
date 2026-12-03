use crate::api::{ApiImpl, AppError, AppResult};
use crate::app::AppHandleExt;
use crate::models::CapsActivation;

pub async fn set_caps_activation(api: ApiImpl, mode: String, window_ms: u32) -> AppResult<()> {
    let mode = serde_json::from_value(serde_json::Value::String(mode)).map_err(|error| {
        AppError::Message(format!("Unknown Caps Lock activation mode: {error}"))
    })?;
    let activation = CapsActivation::new(mode, window_ms)?;
    api.handle()?
        .app_state()
        .settings()
        .set_caps_activation(activation)?;
    Ok(())
}
