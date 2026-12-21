use crate::api::{ApiImpl, AppResult};
use crate::app::AppHandleExt;
use crate::app::chord_package_manager::git::with_repos_store;
use crate::git::GitHubRepoRef;
use crate::state::GitRepo;

pub async fn sync_git_repo(api: ApiImpl, repo: String) -> AppResult<GitRepo> {
    let handle = api.handle()?;
    let repo_ref = GitHubRepoRef::parse(&repo)?;
    let repo = with_repos_store(&handle, move |store| store.sync_repo(repo_ref)).await?;
    handle
        .app_state()
        .chord_package_manager()
        .reload_all()
        .await?;
    Ok(repo)
}
