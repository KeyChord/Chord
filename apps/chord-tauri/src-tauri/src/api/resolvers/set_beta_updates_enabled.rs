use crate::api::{ApiImpl, AppResult};
use crate::app::AppHandleExt;

pub async fn set_beta_updates_enabled(api: ApiImpl, enabled: bool) -> AppResult<()> {
    api.handle()?
        .app_state()
        .settings()
        .set_beta_updates_enabled(enabled)?;
    Ok(())
}
