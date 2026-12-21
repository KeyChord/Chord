use crate::api::{ApiImpl, AppResult};
use crate::app::AppHandleExt;
use crate::app::chord_package_manager::git::with_repos_store;
use crate::default_packages::load_default_packages;

pub async fn reset_default_chords(api: ApiImpl) -> AppResult<()> {
    let handle = api.handle()?;
    let default_packages = load_default_packages()?;
    with_repos_store(&handle, move |store| {
        store.replace_with_pinned_repos(default_packages)
    })
    .await?;

    let manager = handle.app_state().chord_package_manager();
    manager.reload_all().await?;
    // The defaults are the commits this Chord shipped with. Their releases may be newer.
    if let Err(error) = manager.update_packages().await {
        log::warn!("Couldn't update the default packages: {error:#}");
    }
    Ok(())
}
