use crate::define_observable;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use typeshare::typeshare;

#[typeshare]
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct GitReposState {
    pub repos: HashMap<String, GitRepo>,
    pub update_check: PackageUpdateCheck,
}

impl GitReposState {
    pub fn with_repos(self, repos: HashMap<String, GitRepo>) -> Self {
        Self { repos, ..self }
    }
}

/// The full commit ID a repository's checkout is at. Checkouts live in directories named after it.
pub fn installed_revision(repo: &GitRepo) -> Option<String> {
    repo.local_abspath
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| crate::git::normalize_revision(name).ok())
}

#[taurpc::ipc_type]
#[typeshare]
#[derive(Debug)]
#[serde(rename_all = "camelCase")]
pub struct GitRepo {
    pub owner: String,
    pub name: String,
    pub slug: String,
    pub url: String,
    #[typeshare(serialized_as = "String")]
    pub local_abspath: PathBuf,
    #[serde(default)]
    #[typeshare(serialized_as = "Option<String>")]
    pub linked_local_path: Option<PathBuf>,
    #[serde(default)]
    pub is_monorepo: bool,
    pub head_short_sha: Option<String>,
    #[serde(default)]
    pub pinned_rev: Option<String>,
    /// Whether the install follows the repository's `staging` branch (pre-releases) instead of
    /// its `production` branch.
    #[serde(default)]
    pub pre_release: bool,
}

#[typeshare]
#[derive(Debug, Serialize, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PackageUpdateCheck {
    pub checking: bool,
    /// When the last check finished, in milliseconds since the Unix epoch.
    pub checked_at: Option<f64>,
    /// Packages whose repository the last check couldn't reach.
    pub failed: Vec<String>,
}

define_observable! {
    pub struct GitReposObservable(GitReposState);
    id: "git-repos";
}
