use crate::api::{ApiImpl, AppResult};
use crate::app::AppHandleExt;

pub async fn set_control_space_enabled(api: ApiImpl, enabled: bool) -> AppResult<()> {
    api.handle()?
        .app_state()
        .settings()
        .set_control_space_enabled(enabled)?;
    Ok(())
}
