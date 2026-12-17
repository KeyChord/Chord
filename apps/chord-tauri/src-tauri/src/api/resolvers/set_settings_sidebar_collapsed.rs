use crate::api::{ApiImpl, AppResult};
use crate::app::AppHandleExt;

pub async fn set_settings_sidebar_collapsed(api: ApiImpl, collapsed: bool) -> AppResult<()> {
    api.handle()?
        .app_state()
        .settings()
        .set_settings_sidebar_collapsed(collapsed)?;
    Ok(())
}
