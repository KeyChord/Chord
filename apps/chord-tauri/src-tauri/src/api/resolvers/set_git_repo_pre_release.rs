use crate::api::{ApiImpl, AppResult};
use crate::app::AppHandleExt;
use crate::state::GitRepo;

pub async fn set_git_repo_pre_release(
    api: ApiImpl,
    repo: String,
    pre_release: bool,
) -> AppResult<GitRepo> {
    let handle = api.handle()?;
    let manager = handle.app_state().chord_package_manager();
    let (repo, moved) = manager
        .registry
        .git
        .git_repos_store
        .set_pre_release(&repo, pre_release)?;
    if moved {
        manager.reload_all().await?;
    }
    Ok(repo)
}
