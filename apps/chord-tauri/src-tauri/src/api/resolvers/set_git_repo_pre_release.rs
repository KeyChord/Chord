use crate::api::{ApiImpl, AppResult};
use crate::app::AppHandleExt;
use crate::app::chord_package_manager::git::with_repos_store;
use crate::state::GitRepo;

pub async fn set_git_repo_pre_release(
    api: ApiImpl,
    repo: String,
    pre_release: bool,
) -> AppResult<GitRepo> {
    let handle = api.handle()?;
    let (repo, moved) = with_repos_store(&handle, move |store| {
        store.set_pre_release(&repo, pre_release)
    })
    .await?;
    if moved {
        handle
            .app_state()
            .chord_package_manager()
            .reload_all()
            .await?;
    }
    Ok(repo)
}
