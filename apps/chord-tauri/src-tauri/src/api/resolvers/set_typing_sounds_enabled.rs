use crate::api::{ApiImpl, AppResult};
use crate::app::AppHandleExt;

pub async fn set_typing_sounds_enabled(api: ApiImpl, enabled: bool) -> AppResult<()> {
    api.handle()?
        .app_state()
        .settings()
        .set_typing_sounds_enabled(enabled)?;
    Ok(())
}
