use crate::api::{ApiImpl, AppResult};
use crate::app::AppHandleExt;
use crate::models::InstantActivation;

/// Starting a chord in Instant Mode with the Instant Mode key and Push; see
/// `InstantActivation`.
pub async fn set_instant_activation(
    api: ApiImpl,
    enabled: bool,
    require_key: bool,
) -> AppResult<()> {
    api.handle()?
        .app_state()
        .settings()
        .set_instant_activation(InstantActivation {
            enabled,
            require_key,
        })?;
    Ok(())
}
