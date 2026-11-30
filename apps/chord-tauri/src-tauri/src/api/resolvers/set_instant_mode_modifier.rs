use crate::api::{ApiImpl, AppError, AppResult};
use crate::app::AppHandleExt;
use crate::models::InstantModeModifier;

/// Chooses the modifier held for Instant Mode: `meta`, `shift`, `alt` or `control`.
pub async fn set_instant_mode_modifier(api: ApiImpl, modifier: String) -> AppResult<()> {
    let modifier: InstantModeModifier = serde_json::from_value(serde_json::Value::String(modifier))
        .map_err(|error| AppError::Message(format!("unknown Instant Mode key: {error}")))?;
    api.handle()?
        .app_state()
        .settings()
        .set_instant_mode_modifier(modifier)?;
    Ok(())
}
