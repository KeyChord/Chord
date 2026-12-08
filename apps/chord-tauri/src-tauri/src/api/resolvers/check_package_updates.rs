use crate::api::{ApiImpl, AppResult};
use crate::app::AppHandleExt;

pub async fn check_package_updates(api: ApiImpl) -> AppResult<()> {
    api.handle()?
        .app_state()
        .chord_package_manager()
        .update_packages()
        .await?;
    Ok(())
}
