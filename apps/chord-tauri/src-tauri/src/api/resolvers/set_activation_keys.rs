use crate::api::{ApiImpl, AppResult};
use crate::app::AppHandleExt;

pub async fn set_activation_keys(
    api: ApiImpl,
    leader: Option<String>,
    push: String,
) -> AppResult<()> {
    api.handle()?
        .app_state()
        .settings()
        .set_activation_keys(leader.as_deref(), &push)?;
    Ok(())
}
