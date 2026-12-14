use super::super::PackageStore;
use super::{MovedRepo, RELEASE_BRANCHES, UpdateCandidate};
use crate::app::AppHandleExt;
use crate::app::state::AppSingleton;
use crate::git::{
    GitHubRepoRef, materialize_repo_at_revision, materialize_repo_head, repo_head_sha,
};
use crate::state::{
    GitRepo, GitReposObservable, GitReposState, Observable, PackageUpdateCheck, installed_revision,
};
use anyhow::{Context, Result};
use nject::injectable;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_store::{Store, StoreExt};

/// TODO: This should not be a generic "git repos store", but instead should be tailored to the
/// specific use cases of the Git package registry
#[injectable]
pub struct GitReposStore {
    observable: GitReposObservable,
    handle: AppHandle,
    /// Whether an update check is running, so a second one waits for the next.
    #[inject(AtomicBool::new(false))]
    checking: AtomicBool,
}

/// The built-in packages an install has had, so that Chord installs a new one once and leaves
/// one the user removed alone.
const BUILTIN_PACKAGES_STORE: &str = "builtin-packages.json";
const OFFERED_KEY: &str = "offered";

/// How long a check waits for one package's repository.
const REMOTE_HEAD_TIMEOUT: Duration = Duration::from_secs(60);

impl GitReposStore {
    pub(in super::super) fn init(&self) -> Result<()> {
        let mut repos = load_repos(self.store()?.as_ref())?;
        let repos_root = self.github_repos_dir()?;

        let mut changed = false;
        for repo in repos.values_mut() {
            let Ok(resolved_rev) = stored_checkout_revision(repo, &repos_root) else {
                log::warn!(
                    "Unable to resolve cached HEAD for {}; leaving its stored path unchanged",
                    repo.slug
                );
                continue;
            };
            match migrate_checkout(repo, &repos_root, &resolved_rev) {
                Ok(migrated) => changed |= migrated,
                Err(error) => {
                    log::error!(
                        "Cannot migrate {} into ~/.chord/packages: {error:#}",
                        repo.slug
                    );
                    continue;
                }
            }
        }

        if changed {
            rewrite_repos(self.store()?.as_ref(), &repos)?;
        }

        self.observable.set_state(|prev| prev.with_repos(repos))?;
        Ok(())
    }

    pub fn app_cache_dir(&self) -> Result<PathBuf> {
        Ok(self.handle.path().app_cache_dir()?)
    }

    pub fn store(&self) -> Result<Arc<Store<Wry>>> {
        Ok(self.handle.store("repos.json")?)
    }

    pub fn has_persisted_state(&self) -> Result<bool> {
        let path = tauri_plugin_store::resolve_store_path(&self.handle, "repos.json")?;
        Ok(path.exists())
    }

    fn save(&self) -> Result<()> {
        self.store()?.save()?;
        Ok(())
    }

    fn upsert(&self, repo: GitRepo) -> Result<()> {
        let key = repo.slug.clone();
        self.store()?.set(key.clone(), serde_json::to_value(&repo)?);
        self.save()?;
        self.observable.set_state(|prev| {
            let mut repos = prev.repos.clone();
            repos.insert(key, repo);
            prev.with_repos(repos)
        })?;
        Ok(())
    }

    fn replace_all(&self, repos: HashMap<String, GitRepo>) -> Result<()> {
        rewrite_repos(self.store()?.as_ref(), &repos)?;
        self.observable.set_state(|prev| prev.with_repos(repos))?;
        Ok(())
    }

    pub fn remove_repo(&self, slug: &str) -> Result<()> {
        let id = slug.trim().to_string();
        anyhow::ensure!(!id.is_empty(), "Repository cannot be empty");
        ensure_repo_removable(&id)?;

        let state = self.observable.get_state()?;
        let mut repos = state.repos.clone();
        let removed_repo = repos
            .remove(&id)
            .with_context(|| format!("Repository {id} has not been added yet"))?;

        self.store()?.delete(&id);
        self.save()?;
        self.observable.set_state(|prev| prev.with_repos(repos))?;
        log::debug!(
            "Removed active repository {}; retained immutable cache entry at {}",
            id,
            removed_repo.local_abspath.display()
        );
        Ok(())
    }

    pub fn github_repos_dir(&self) -> Result<PathBuf> {
        Ok(PackageStore::for_app(&self.handle)?.github_dir())
    }

    pub fn add_repo(&self, repo_ref: GitHubRepoRef) -> Result<GitRepo> {
        let repo_ref = GitHubRepoRef::parse(&repo_ref.slug())?;
        ensure_official_install(&repo_ref)?;
        if let Some(repo) = self
            .observable
            .get_state()?
            .repos
            .values()
            .find(|repo| repo.slug.eq_ignore_ascii_case(&repo_ref.slug()))
        {
            // Adding an already installed package is idempotent, including pinned versions.
            return Ok(repo.clone());
        }
        let repos_root = self.github_repos_dir()?;
        let repo = materialize_repo_head(&repo_ref, &repos_root)?;
        self.upsert(repo.clone())?;
        Ok(self.install_release(repo))
    }

    /// A repository just installed at its default branch, moved to its newest release if it has
    /// one. Without a connection it stays at the default branch until the next update check.
    fn install_release(&self, repo: GitRepo) -> GitRepo {
        let release =
            crate::git::remote_ref_shas(&repo.local_abspath, &repo.url, &RELEASE_BRANCHES).map(
                |branches| super::release_revision(&branches, repo.pre_release).map(str::to_owned),
            );
        match release {
            Ok(Some(rev)) if installed_revision(&repo).as_deref() != Some(rev.as_str()) => self
                .move_to_revision(&repo.slug, &rev)
                .unwrap_or_else(|error| {
                    log::warn!("Couldn't install the release of {}: {error:#}", repo.slug);
                    repo
                }),
            Ok(_) => repo,
            Err(error) => {
                log::warn!("Couldn't look up the releases of {}: {error:#}", repo.slug);
                repo
            }
        }
    }

    /// Moves a repository to its newest release, or, when it has no release branches, to the
    /// newest commit on its default branch.
    pub fn sync_repo(&self, repo_ref: GitHubRepoRef) -> Result<GitRepo> {
        let repos_root = self.github_repos_dir()?;
        let state = self.observable.get_state()?;
        let current_repo = state
            .repos
            .get(&repo_ref.slug())
            .with_context(|| format!("Repository {} has not been added yet", repo_ref.slug()))?
            .clone();
        let branches = crate::git::remote_ref_shas(
            &current_repo.local_abspath,
            &current_repo.url,
            &RELEASE_BRANCHES,
        )?;
        if let Some(rev) = super::release_revision(&branches, current_repo.pre_release) {
            return self.move_to_revision(&current_repo.slug, rev);
        }
        anyhow::ensure!(
            current_repo.pinned_rev.is_none(),
            "Pinned repository {} cannot be synced to HEAD",
            repo_ref.slug()
        );

        let mut repo = materialize_repo_head(&repo_ref, &repos_root)?;
        repo.pre_release = current_repo.pre_release;
        self.upsert(repo.clone())?;
        Ok(repo)
    }

    /// Switches a repository between releases and pre-releases, and moves it to the newest one
    /// of those. Returns the repository and whether it moved.
    pub fn set_pre_release(&self, slug: &str, pre_release: bool) -> Result<(GitRepo, bool)> {
        let mut repo = self
            .observable
            .get_state()?
            .repos
            .get(slug)
            .with_context(|| format!("Repository {slug} has not been added yet"))?
            .clone();
        repo.pre_release = pre_release;
        self.upsert(repo.clone())?;
        let branches =
            crate::git::remote_ref_shas(&repo.local_abspath, &repo.url, &RELEASE_BRANCHES)?;
        let Some(rev) = super::release_revision(&branches, pre_release) else {
            return Ok((repo, false));
        };
        let moved = self.move_to_revision(slug, rev)?;
        let changed = moved.local_abspath != repo.local_abspath;
        Ok((moved, changed))
    }

    pub fn replace_with_pinned_repos(&self, repos: Vec<PinnedGitRepoSpec>) -> Result<Vec<GitRepo>> {
        let repos_root = self.github_repos_dir()?;
        let previous_repos = self.observable.get_state()?.repos.clone();
        let desired_slugs = repos
            .iter()
            .map(|repo| repo.repo_ref.slug())
            .collect::<HashSet<_>>();

        let mut next_repos = HashMap::with_capacity(repos.len());
        for mut spec in repos {
            spec.repo_ref = GitHubRepoRef::parse(&spec.repo_ref.slug())?;
            spec.rev = crate::git::normalize_revision(&spec.rev)?;
            let repo_path = spec.repo_ref.local_abspath(&repos_root, &spec.rev);
            materialize_repo_at_revision(&spec.repo_ref, &repo_path, &spec.rev)?;
            let repo = spec.repo_ref.into_pinned_repo(&repos_root, spec.rev);
            next_repos.insert(repo.slug.clone(), repo);
        }

        self.replace_all(next_repos.clone())?;

        for repo in previous_repos
            .values()
            .filter(|repo| !desired_slugs.contains(&repo.slug))
        {
            log::debug!(
                "Deactivated repository {}; retained immutable cache entry at {}",
                repo.slug,
                repo.local_abspath.display()
            );
        }

        Ok(next_repos.into_values().collect())
    }

    pub fn ensure_pinned_repos(&self, repos: Vec<PinnedGitRepoSpec>) -> Result<()> {
        let repos_root = self.github_repos_dir()?;
        let state = self.observable.get_state()?;
        let mut current_repos = state.repos.clone();

        for mut spec in repos {
            spec.repo_ref = GitHubRepoRef::parse(&spec.repo_ref.slug())?;
            spec.rev = crate::git::normalize_revision(&spec.rev)?;
            let repo_path = spec.repo_ref.local_abspath(&repos_root, &spec.rev);
            materialize_repo_at_revision(&spec.repo_ref, &repo_path, &spec.rev)?;
            let mut repo = spec.repo_ref.into_pinned_repo(&repos_root, spec.rev);
            repo.pre_release = current_repos
                .get(&repo.slug)
                .is_some_and(|previous| previous.pre_release);
            current_repos.insert(repo.slug.clone(), repo);
        }

        for repo in current_repos.values() {
            self.store()?
                .set(repo.slug.clone(), serde_json::to_value(repo)?);
        }
        self.save()?;
        self.observable
            .set_state(|prev| prev.with_repos(current_repos))?;
        Ok(())
    }

    fn builtin_packages_store(&self) -> Result<Arc<Store<Wry>>> {
        Ok(self.handle.store(BUILTIN_PACKAGES_STORE)?)
    }

    /// Installs the built-in packages this install hasn't had yet, and removes the ones Chord
    /// no longer ships that are still at the commit it installed. Every other installed package
    /// moves only to its repository's releases (see `check_updates`).
    pub fn reconcile_default_repos(&self, first_run: bool) -> Result<()> {
        let installed = self
            .observable
            .get_state()?
            .repos
            .values()
            .map(|repo| (repo.slug.clone(), repo.pinned_rev.clone()))
            .collect::<Vec<_>>();
        let store = self.builtin_packages_store()?;
        let offered = if first_run {
            Some(Vec::new())
        } else {
            store
                .get(OFFERED_KEY)
                .and_then(|value| serde_json::from_value::<Vec<String>>(value).ok())
        };
        let plan = crate::default_packages::plan_default_packages(&installed, offered.as_deref())?;
        if !plan.install.is_empty() || !plan.remove.is_empty() {
            log::info!(
                "Installing the new built-in packages {:?}, removing {:?}",
                plan.install
                    .iter()
                    .map(|spec| format!("{}@{}", spec.repo_ref.slug(), spec.rev))
                    .collect::<Vec<_>>(),
                plan.remove
            );
        }
        if !plan.install.is_empty() {
            self.ensure_pinned_repos(plan.install)?;
        }
        for slug in &plan.remove {
            self.remove_repo(slug)?;
        }
        // Saved last, so a launch that couldn't download a new package tries again.
        if offered.as_ref() != Some(&plan.offered) {
            store.set(OFFERED_KEY, serde_json::to_value(&plan.offered)?);
            store.save()?;
        }
        Ok(())
    }

    /// Moves every installed package whose repository has a newer release (see
    /// `release_revision`) to it, and returns the ones it moved. Returns at once, moving
    /// nothing, if another check is running.
    pub async fn check_updates(&self) -> Result<Vec<MovedRepo>> {
        if self
            .checking
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok(Vec::new());
        }
        let result = self.run_update_check().await;
        self.checking.store(false, Ordering::SeqCst);
        if result.is_err() {
            self.observable.set_state(|prev| GitReposState {
                update_check: PackageUpdateCheck {
                    checking: false,
                    ..prev.update_check.clone()
                },
                ..prev
            })?;
        }
        result
    }

    async fn run_update_check(&self) -> Result<Vec<MovedRepo>> {
        self.observable.set_state(|prev| GitReposState {
            update_check: PackageUpdateCheck {
                checking: true,
                ..prev.update_check.clone()
            },
            ..prev
        })?;
        let candidates = super::plan_update_check(&self.observable.get_state()?.repos);
        let lookups = candidates
            .into_iter()
            .map(|candidate| {
                let checkout = candidate.checkout.clone();
                let url = candidate.url.clone();
                let lookup = tauri::async_runtime::spawn_blocking(move || {
                    crate::git::remote_ref_shas(&checkout, &url, &RELEASE_BRANCHES)
                });
                (candidate, lookup)
            })
            .collect::<Vec<_>>();
        let mut releases = Vec::<(UpdateCandidate, String)>::new();
        let mut failed = Vec::new();
        for (candidate, lookup) in lookups {
            let branches = match tokio::time::timeout(REMOTE_HEAD_TIMEOUT, lookup).await {
                Ok(Ok(branches)) => branches,
                Ok(Err(error)) => Err(anyhow::anyhow!("{error}")),
                Err(_) => Err(anyhow::anyhow!("No answer within {REMOTE_HEAD_TIMEOUT:?}")),
            };
            match branches {
                Ok(branches) => {
                    if let Some(rev) = candidate.update_to(&branches) {
                        releases.push((candidate, rev));
                    }
                }
                Err(error) => {
                    log::warn!("Couldn't check {} for updates: {error:#}", candidate.slug);
                    failed.push(candidate.slug);
                }
            }
        }
        let mut moved = Vec::new();
        for (candidate, rev) in releases {
            let current = self
                .observable
                .get_state()?
                .repos
                .get(&candidate.slug)
                .cloned();
            // Removed, moved or switched channel while the check ran.
            if current.as_ref().is_none_or(|repo| {
                repo.pre_release != candidate.pre_release
                    || installed_revision(repo).as_deref() != Some(candidate.installed_rev.as_str())
            }) {
                continue;
            }
            let slug = candidate.slug.clone();
            let install = tauri::async_runtime::spawn_blocking({
                let handle = self.handle.clone();
                let rev = rev.clone();
                move || {
                    handle
                        .app_state()
                        .chord_package_manager()
                        .registry
                        .git
                        .git_repos_store
                        .move_to_revision(&slug, &rev)
                }
            });
            match install
                .await
                .map_err(anyhow::Error::from)
                .and_then(|result| result)
            {
                Ok(repo) if repo.local_abspath != candidate.checkout => {
                    log::info!("Updated {} to {rev}", candidate.slug);
                    moved.push(MovedRepo {
                        slug: candidate.slug,
                        from: candidate.checkout,
                        to: repo.local_abspath,
                    });
                }
                Ok(_) => {}
                Err(error) => {
                    log::warn!("Couldn't update {} to {rev}: {error:#}", candidate.slug);
                    failed.push(candidate.slug);
                }
            }
        }
        failed.sort();
        let checked_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis() as f64;
        self.observable.set_state(|prev| GitReposState {
            update_check: PackageUpdateCheck {
                checking: false,
                checked_at: Some(checked_at),
                failed: failed.clone(),
            },
            ..prev
        })?;
        Ok(moved)
    }

    /// Moves a package to `rev` and returns it, unless a chords file at `rev` needs a newer
    /// Chord: then it stays where it is and is returned unchanged, so it updates once Chord does.
    pub fn move_to_revision(&self, slug: &str, rev: &str) -> Result<GitRepo> {
        let current = self
            .observable
            .get_state()?
            .repos
            .get(slug)
            .with_context(|| format!("Repository {slug} has not been added yet"))?
            .clone();
        let repo_ref = GitHubRepoRef::parse(slug)?;
        let rev = crate::git::normalize_revision(rev)?;
        let repos_root = self.github_repos_dir()?;
        let checkout = repo_ref.local_abspath(&repos_root, &rev);
        materialize_repo_at_revision(&repo_ref, &checkout, &rev)?;
        if let Some(reason) = super::unmet_chord_requirement(&checkout)? {
            log::warn!("Keeping {slug} at its installed commit until Chord is updated: {reason}");
            return Ok(current);
        }
        let mut repo = repo_ref.into_repo_at_revision(&repos_root, rev);
        repo.pre_release = current.pre_release;
        self.upsert(repo.clone())?;
        Ok(repo)
    }
}

fn ensure_official_install(repo: &GitHubRepoRef) -> Result<()> {
    anyhow::ensure!(super::git::is_official_repo(&repo.slug()),
        "Third-party packages must be downloaded and extracted manually into ~/.chord/packages/<name>. Quit and restart Chord, then approve the package in the Chords tab. Only install packages from people you trust or after auditing their code.");
    Ok(())
}

#[cfg(test)]
mod installation_trust_tests {
    use super::*;

    #[test]
    fn third_party_repositories_require_manual_installation_before_any_download() {
        for source in ["someone/chords-test", "https://github.com/not-keychord/chords-menu"] {
            let error = ensure_official_install(&GitHubRepoRef::parse(source).unwrap()).unwrap_err().to_string();
            assert!(error.contains("~/.chord/packages/<name>"));
            assert!(error.contains("Quit and restart Chord"));
            assert!(error.contains("approve the package in the Chords tab"));
        }
        ensure_official_install(&GitHubRepoRef::parse("KeyChord/chords-menu").unwrap()).unwrap();
    }
}

pub(crate) fn stored_checkout_revision(repo: &GitRepo, root: &std::path::Path) -> Result<String> {
    if let Ok(revision) = repo_head_sha(&repo.local_abspath) {
        return Ok(revision);
    }
    // Recover if the app stopped after moving a checkout but before saving repos.json.
    let revision = repo
        .pinned_rev
        .as_deref()
        .or_else(|| {
            repo.local_abspath
                .file_name()
                .and_then(|name| name.to_str())
        })
        .context("Repository has no recoverable revision")?;
    let revision = crate::git::normalize_revision(revision)?;
    let reference = GitHubRepoRef::parse(&format!("{}/{}", repo.owner, repo.name))?;
    crate::git::verify_repo_at_revision(&reference.local_abspath(root, &revision), &revision)?;
    Ok(revision)
}

pub(crate) fn migrate_checkout(
    repo: &mut GitRepo,
    root: &std::path::Path,
    revision: &str,
) -> Result<bool> {
    let revision = crate::git::normalize_revision(revision)?;
    let reference = GitHubRepoRef::parse(&format!("{}/{}", repo.owner, repo.name))?;
    let expected = reference.local_abspath(root, &revision);
    let changed = repo.local_abspath != expected;
    if changed {
        if expected.exists() {
            crate::git::verify_repo_at_revision(&expected, &revision)?;
        } else {
            super::super::package_store::migrate_directory(&repo.local_abspath, &expected)?;
        }
        repo.local_abspath = expected;
    }
    let short = Some(revision.chars().take(7).collect());
    let changed = changed || repo.head_short_sha != short;
    repo.head_short_sha = short;
    Ok(changed)
}

fn ensure_repo_removable(slug: &str) -> Result<()> {
    anyhow::ensure!(
        !slug.eq_ignore_ascii_case(crate::models::CORE_CHORD_REPO),
        "Chord's core bindings are required and cannot be removed"
    );
    Ok(())
}

#[cfg(test)]
mod core_protection_tests {
    use super::*;

    #[test]
    fn core_repo_cannot_be_removed_but_other_pinned_repos_can() {
        for slug in [
            "KeyChord/chords-chord",
            "keychord/chords-chord",
            "KEYCHORD/CHORDS-CHORD",
        ] {
            assert!(ensure_repo_removable(slug).is_err());
        }
        ensure_repo_removable("KeyChord/chords-os").unwrap();
    }
}

#[derive(Debug, Clone)]
pub struct PinnedGitRepoSpec {
    pub repo_ref: GitHubRepoRef,
    pub rev: String,
}

pub fn load_repos(store: &Store<Wry>) -> Result<HashMap<String, GitRepo>> {
    let entries = store.entries();
    let mut repos = HashMap::new();
    let mut should_rewrite = false;

    for (key, value) in entries {
        match serde_json::from_value::<GitRepo>(value) {
            Ok(repo) => {
                if key != repo.slug {
                    log::warn!(
                        "Normalizing git repo store key from {} to {}",
                        key,
                        repo.slug
                    );
                    should_rewrite = true;
                }

                repos.insert(repo.slug.clone(), repo);
            }
            Err(error) => {
                log::warn!("Skipping invalid git repo store entry {key}: {error}");
                should_rewrite = true;
            }
        }
    }

    if should_rewrite {
        rewrite_repos(store, &repos)?;
    }

    Ok(repos)
}

pub fn rewrite_repos(store: &Store<Wry>, repos: &HashMap<String, GitRepo>) -> Result<()> {
    let desired_slugs = repos.keys().cloned().collect::<HashSet<_>>();
    for (slug, _) in store.entries() {
        if !desired_slugs.contains(&slug) {
            store.delete(&slug);
        }
    }
    for (slug, repo) in repos {
        let value = serde_json::to_value(repo)
            .with_context(|| format!("Failed to serialize repo {slug}"))?;
        store.set(slug.clone(), value);
    }
    store.save()?;
    Ok(())
}
