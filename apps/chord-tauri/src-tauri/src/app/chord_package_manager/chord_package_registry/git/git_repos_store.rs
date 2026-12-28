use super::super::PackageStore;
use super::{RELEASE_BRANCHES, UpdateCandidate};
use crate::app::AppHandleExt;
use crate::json_store::{JsonStore, JsonStoreExt, JsonValues};
use crate::git::{
    GitHubRepoRef, materialize_repo_at_revision, materialize_repo_head, repo_head_sha,
};
use crate::state::{GitRepo, GitReposObservable, GitReposState, Observable, installed_revision};
use anyhow::{Context, Result};
use nject::injectable;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tauri::AppHandle;
use tokio::sync::Semaphore;

#[injectable]
pub struct GitReposStore {
    observable: GitReposObservable,
    handle: AppHandle,
    /// Held while the installed packages change, from reading them to publishing the result.
    #[inject(parking_lot::Mutex::new(()))]
    commits: parking_lot::Mutex<()>,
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

/// How many packages download at once, so that one slow repository doesn't hold up the others.
const DOWNLOADS: usize = 6;

impl GitReposStore {
    pub(in super::super) fn init(&self) -> Result<()> {
        let mut repos = saved_repos(&self.store()?.values());
        let repos_root = self.github_repos_dir()?;
        for repo in repos.values_mut() {
            let Ok(resolved_rev) = stored_checkout_revision(repo, &repos_root) else {
                log::warn!(
                    "Unable to resolve cached HEAD for {}; leaving its stored path unchanged",
                    repo.slug
                );
                continue;
            };
            if let Err(error) = migrate_checkout(repo, &repos_root, &resolved_rev) {
                log::error!(
                    "Cannot migrate {} into ~/.chord/packages: {error:#}",
                    repo.slug
                );
            }
        }
        self.commit(|installed| {
            *installed = repos;
            Ok(())
        })
    }

    /// The one way installed packages change. `change` starts from the packages as they are now,
    /// not from a copy read before a download, and nothing changes unless it can be saved.
    fn commit<R>(
        &self,
        change: impl FnOnce(&mut HashMap<String, GitRepo>) -> Result<R>,
    ) -> Result<R> {
        let _commit = self.commits.lock();
        let mut repos = self.observable.get_state()?.repos;
        let result = change(&mut repos)?;
        self.store()?.update(|values| write_repos(values, &repos))?;
        self.observable.set_state(|_| GitReposState { repos })?;
        Ok(result)
    }

    /// The installed repositories, by slug.
    pub fn repos(&self) -> Result<HashMap<String, GitRepo>> {
        Ok(self.observable.get_state()?.repos)
    }

    fn installed(&self, slug: &str) -> Result<GitRepo> {
        self.repos()?
            .remove(slug)
            .with_context(|| format!("Repository {slug} has not been added yet"))
    }

    fn store(&self) -> Result<Arc<JsonStore>> {
        self.handle.json_store("repos.json")
    }

    pub fn has_persisted_state(&self) -> Result<bool> {
        Ok(self.store()?.exists())
    }

    pub fn remove_repo(&self, slug: &str) -> Result<()> {
        let id = slug.trim();
        anyhow::ensure!(!id.is_empty(), "Repository cannot be empty");
        ensure_repo_removable(id)?;
        // First, so that a built-in package is never gone without Chord knowing it was here.
        if crate::default_packages::is_default_package(id)? {
            let store = self.handle.json_store(BUILTIN_PACKAGES_STORE)?;
            record_offered(&store, id)?;
        }
        let removed = self.commit(|repos| {
            repos
                .remove(id)
                .with_context(|| format!("Repository {id} has not been added yet"))
        })?;
        log::debug!(
            "Removed active repository {id}; retained immutable cache entry at {}",
            removed.local_abspath.display()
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
            .repos()?
            .into_values()
            .find(|repo| repo.slug.eq_ignore_ascii_case(&repo_ref.slug()))
        {
            // Adding an already installed package is idempotent, including pinned versions.
            return Ok(repo);
        }
        let repos_root = self.github_repos_dir()?;
        let repo = materialize_repo_head(&repo_ref, &repos_root)?;
        // Added meanwhile, from another window, say: that one stays.
        let repo = self.commit(|repos| Ok(repos.entry(repo.slug.clone()).or_insert(repo).clone()))?;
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
            Ok(Some(rev)) if installed_revision(&repo).as_deref() != Some(rev.as_str()) => {
                match self.move_to_revision(&repo, &rev) {
                    Ok(moved) => moved.unwrap_or(repo),
                    Err(error) => {
                        log::warn!("Couldn't install the release of {}: {error:#}", repo.slug);
                        repo
                    }
                }
            }
            Ok(_) => repo,
            Err(error) => {
                log::warn!("Couldn't look up the releases of {}: {error:#}", repo.slug);
                repo
            }
        }
    }

    /// Switches a repository between releases and pre-releases, and moves it to the newest one
    /// of those. Returns the repository and whether it moved.
    pub fn set_pre_release(&self, slug: &str, pre_release: bool) -> Result<(GitRepo, bool)> {
        let repo = self.commit(|repos| {
            let repo = repos
                .get_mut(slug)
                .with_context(|| format!("Repository {slug} has not been added yet"))?;
            repo.pre_release = pre_release;
            Ok(repo.clone())
        })?;
        let branches =
            crate::git::remote_ref_shas(&repo.local_abspath, &repo.url, &RELEASE_BRANCHES)?;
        let Some(rev) = super::release_revision(&branches, pre_release) else {
            return Ok((repo, false));
        };
        let current = match self.move_to_revision(&repo, rev)? {
            Some(moved) => moved,
            None => self.installed(slug)?,
        };
        let changed = current.local_abspath != repo.local_abspath;
        Ok((current, changed))
    }

    /// Makes these the only installed packages. Every one is downloaded first, so without a
    /// connection the installed ones stay.
    pub fn replace_with_pinned_repos(&self, specs: Vec<PinnedGitRepoSpec>) -> Result<()> {
        let mut next = HashMap::with_capacity(specs.len());
        for spec in specs {
            let repo = self.download_pinned(spec)?;
            next.insert(repo.slug.clone(), repo);
        }
        self.commit(|repos| {
            *repos = next;
            Ok(())
        })
    }

    /// Installs these, a few at a time and each as soon as it is downloaded, so one that fails, or
    /// quitting halfway, doesn't cost the others. Calls `on_install` after each, from the thread
    /// that downloaded it. The error names every one that failed.
    pub fn ensure_pinned_repos(
        &self,
        specs: Vec<PinnedGitRepoSpec>,
        on_install: &(dyn Fn() + Sync),
    ) -> Result<()> {
        let results = map_parallel(&specs, DOWNLOADS, |spec| {
            let installed = self.download_pinned(spec.clone()).and_then(|mut repo| {
                self.commit(|repos| {
                    repo.pre_release = repos
                        .get(&repo.slug)
                        .is_some_and(|previous| previous.pre_release);
                    repos.insert(repo.slug.clone(), repo);
                    Ok(())
                })
            });
            installed
                .map(|()| on_install())
                .map_err(|error| format!("{}: {error:#}", spec.repo_ref.slug()))
        });
        let failed = results
            .into_iter()
            .filter_map(Result::err)
            .collect::<Vec<_>>();
        anyhow::ensure!(
            failed.is_empty(),
            "Couldn't install {}",
            failed.join("; ")
        );
        Ok(())
    }

    fn download_pinned(&self, spec: PinnedGitRepoSpec) -> Result<GitRepo> {
        let repos_root = self.github_repos_dir()?;
        let repo_ref = GitHubRepoRef::parse(&spec.repo_ref.slug())?;
        let rev = crate::git::normalize_revision(&spec.rev)?;
        let checkout = repo_ref.local_abspath(&repos_root, &rev);
        materialize_repo_at_revision(&repo_ref, &checkout, &rev)?;
        Ok(repo_ref.into_pinned_repo(&repos_root, rev))
    }

    /// Installs the built-in packages this install hasn't had yet, and removes the ones Chord
    /// no longer ships that are still at the commit it installed. Every other installed package
    /// moves only to its repository's releases (see `check_updates`). Calls `on_install` after
    /// each one it installs. Returns whether the installed packages changed, even if some couldn't
    /// be downloaded.
    pub fn reconcile_default_repos(&self, on_install: &(dyn Fn() + Sync)) -> (bool, Result<()>) {
        let before = self.repos().unwrap_or_default();
        let result = self.install_missing_defaults(&before, on_install);
        let changed = self.repos().is_ok_and(|repos| {
            repos.len() != before.len() || repos.keys().any(|slug| !before.contains_key(slug))
        });
        (changed, result)
    }

    fn install_missing_defaults(
        &self,
        installed: &HashMap<String, GitRepo>,
        on_install: &(dyn Fn() + Sync),
    ) -> Result<()> {
        let store = self.handle.json_store(BUILTIN_PACKAGES_STORE)?;
        let saved = store.read::<Vec<String>>(OFFERED_KEY);
        let offered = offered_packages(installed.is_empty(), saved.clone());
        let installed = installed
            .values()
            .map(|repo| (repo.slug.clone(), repo.pinned_rev.clone()))
            .collect::<Vec<_>>();
        let plan = crate::default_packages::plan_default_packages(&installed, offered.as_deref())?;
        // Saved before the downloads. Without it the next launch would take the ones that fail, or
        // that quitting cuts off, for ones the user removed. That launch adds those installed now.
        if saved.as_ref() != Some(&plan.offered) {
            store.set(OFFERED_KEY, &plan.offered)?;
        }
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
            self.ensure_pinned_repos(plan.install, on_install)?;
        }
        for slug in &plan.remove {
            self.remove_repo(slug)?;
        }
        Ok(())
    }

    /// Moves every installed package whose repository has a newer release (see
    /// `release_revision`) to it, and returns the slugs of those it moved. Returns at once,
    /// moving nothing, if another check is running.
    pub async fn check_updates(&self) -> Result<Vec<String>> {
        if self
            .checking
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok(Vec::new());
        }
        let result = self.run_update_check().await;
        self.checking.store(false, Ordering::SeqCst);
        result
    }

    async fn run_update_check(&self) -> Result<Vec<String>> {
        let candidates = super::plan_update_check(&self.observable.get_state()?.repos);
        let downloads = Arc::new(Semaphore::new(DOWNLOADS));
        // Each package updates as soon as its own repository has answered.
        let updates = candidates
            .into_iter()
            .map(|candidate| {
                let slug = candidate.slug.clone();
                let update = update_package(self.handle.clone(), candidate, downloads.clone());
                (slug, tauri::async_runtime::spawn(update))
            })
            .collect::<Vec<_>>();
        let mut moved = Vec::new();
        for (slug, update) in updates {
            match update.await.unwrap_or_else(|error| Err(error.into())) {
                Ok(true) => moved.push(slug),
                Ok(false) => {}
                Err(error) => {
                    log::warn!("Couldn't update {slug}: {error:#}");
                }
            }
        }
        Ok(moved)
    }

    /// Moves a package from the commit it was seen at to `rev` and returns it. If a chords file at
    /// `rev` needs a newer Chord it is returned unchanged, so it updates once Chord does. `None`
    /// if the package was removed, moved or switched channel during the download.
    fn move_to_revision(&self, from: &GitRepo, rev: &str) -> Result<Option<GitRepo>> {
        let slug = &from.slug;
        let repo_ref = GitHubRepoRef::parse(slug)?;
        let rev = crate::git::normalize_revision(rev)?;
        let repos_root = self.github_repos_dir()?;
        let checkout = repo_ref.local_abspath(&repos_root, &rev);
        materialize_repo_at_revision(&repo_ref, &checkout, &rev)?;
        if let Some(reason) = super::unmet_chord_requirement(&checkout)? {
            log::warn!("Keeping {slug} at its installed commit until Chord is updated: {reason}");
            return Ok(Some(from.clone()));
        }
        let mut repo = repo_ref.into_repo_at_revision(&repos_root, rev);
        repo.pre_release = from.pre_release;
        self.commit(|repos| Ok(replace_unchanged(repos, from, repo)))
    }
}

/// Adds a package to the saved built-in packages an install has had. Until a launch has saved
/// some there is nothing to add to: `plan_default_packages` works out which it has had.
fn record_offered(store: &JsonStore, slug: &str) -> Result<()> {
    store.update(|values| {
        if let Some(offered) = values.get_mut(OFFERED_KEY).and_then(|v| v.as_array_mut()) {
            let slug = serde_json::Value::from(slug.to_ascii_lowercase());
            if !offered.contains(&slug) {
                offered.push(slug);
            }
        }
        Ok(())
    })
}

/// The built-in packages an install has had, from the ones it saved. Without any package
/// installed or saved, this is its first launch, or it was offline until now. Chord's own package,
/// which only the macOS defaults include, can't be removed: if it was saved but nothing is
/// installed, the installed packages were lost, not removed, and all of them are installed again.
fn offered_packages(none_installed: bool, saved: Option<Vec<String>>) -> Option<Vec<String>> {
    if !none_installed {
        return saved;
    }
    let removed = saved.filter(|slugs| slugs.iter().all(|slug| ensure_repo_removable(slug).is_ok()));
    Some(removed.unwrap_or_default())
}

/// Moves a package to its newest release if its repository has one other than the installed
/// commit. Returns whether it moved.
async fn update_package(
    handle: AppHandle,
    candidate: UpdateCandidate,
    downloads: Arc<Semaphore>,
) -> Result<bool> {
    let checkout = candidate.checkout.clone();
    let url = candidate.url.clone();
    let lookup = tauri::async_runtime::spawn_blocking(move || {
        crate::git::remote_ref_shas(&checkout, &url, &RELEASE_BRANCHES)
    });
    let branches = tokio::time::timeout(REMOTE_HEAD_TIMEOUT, lookup)
        .await
        .with_context(|| format!("No answer within {REMOTE_HEAD_TIMEOUT:?}"))???;
    let Some(rev) = candidate.update_to(&branches) else {
        return Ok(false);
    };
    let _download = downloads.acquire_owned().await?;
    with_repos_store(&handle, move |store| {
        let Some(current) = store.repos()?.remove(&candidate.slug) else {
            return Ok(false);
        };
        // Moved or switched channel while the check ran.
        if current.pre_release != candidate.pre_release
            || installed_revision(&current).as_deref() != Some(candidate.installed_rev.as_str())
        {
            return Ok(false);
        }
        let moved = store
            .move_to_revision(&current, &rev)
            .with_context(|| format!("Couldn't move it to {rev}"))?
            .is_some_and(|repo| repo.local_abspath != candidate.checkout);
        if moved {
            log::info!("Updated {} to {rev}", candidate.slug);
        }
        Ok(moved)
    })
    .await
}

/// `work` done for each item, on up to `workers` threads. The results keep the items' order.
fn map_parallel<T: Sync, R: Send>(
    items: &[T],
    workers: usize,
    work: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let done = parking_lot::Mutex::new(Vec::with_capacity(items.len()));
    std::thread::scope(|scope| {
        for _ in 0..workers.min(items.len()) {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(index) else {
                        break;
                    };
                    let result = work(item);
                    done.lock().push((index, result));
                }
            });
        }
    });
    let mut done = done.into_inner();
    done.sort_by_key(|(index, _)| *index);
    done.into_iter().map(|(_, result)| result).collect()
}

/// Runs git work, which blocks for as long as the network takes, away from the async threads.
pub async fn with_repos_store<R: Send + 'static>(
    handle: &AppHandle,
    work: impl FnOnce(&GitReposStore) -> Result<R> + Send + 'static,
) -> Result<R> {
    let handle = handle.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = handle.app_state();
        work(&state.chord_package_manager().registry.git.git_repos_store)
    })
    .await?
}

/// Puts `next` in place of an installed package that is still as it was in `from`.
fn replace_unchanged(
    repos: &mut HashMap<String, GitRepo>,
    from: &GitRepo,
    next: GitRepo,
) -> Option<GitRepo> {
    let current = repos.get_mut(&from.slug)?;
    if current.pre_release != from.pre_release
        || installed_revision(current) != installed_revision(from)
    {
        return None;
    }
    *current = next.clone();
    Some(next)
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
    fn removing_every_built_in_package_keeps_them_removed() {
        let desktop = vec!["keychord/chords-menu".to_owned()];
        assert_eq!(
            offered_packages(true, Some(desktop.clone())),
            Some(desktop)
        );
        assert_eq!(offered_packages(true, None), Some(Vec::new()));
        // The core package can't be removed, so this install lost its packages.
        let macos = vec![
            "keychord/chords-chord".to_owned(),
            "keychord/chords-menu".to_owned(),
        ];
        assert_eq!(offered_packages(true, Some(macos)), Some(Vec::new()));
    }

    #[test]
    fn a_package_is_recorded_once_and_only_after_a_launch_saved_some() {
        let dir = tempfile::tempdir().unwrap();
        let store = JsonStore::open(dir.path().join(BUILTIN_PACKAGES_STORE)).unwrap();
        record_offered(&store, "KeyChord/chords-menu").unwrap();
        assert!(!store.exists());
        store.set(OFFERED_KEY, ["keychord/chords-chord"]).unwrap();
        for _ in 0..2 {
            record_offered(&store, "KeyChord/chords-menu").unwrap();
        }
        assert_eq!(
            store.read::<Vec<String>>(OFFERED_KEY).unwrap(),
            ["keychord/chords-chord", "keychord/chords-menu"]
        );
    }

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

/// The saved repositories this version can read, by slug.
fn saved_repos(values: &JsonValues) -> HashMap<String, GitRepo> {
    values
        .iter()
        .filter_map(|(key, value)| {
            serde_json::from_value::<GitRepo>(value.clone())
                .inspect_err(|error| log::warn!("Skipping the saved repository {key}: {error}"))
                .ok()
        })
        .map(|repo| (repo.slug.clone(), repo))
        .collect()
}

/// Makes the saved repositories match `repos`. An entry this version can't read stays, for the
/// Chord that wrote it.
fn write_repos(values: &mut JsonValues, repos: &HashMap<String, GitRepo>) -> Result<()> {
    values.retain(|_, value| serde_json::from_value::<GitRepo>(value.clone()).is_err());
    for (slug, repo) in repos {
        values.insert(slug.clone(), serde_json::to_value(repo)?);
    }
    Ok(())
}

#[cfg(test)]
mod commit_tests {
    use super::*;
    use serde_json::json;

    fn repo(slug: &str, revision: char, pre_release: bool) -> GitRepo {
        let revision = revision.to_string().repeat(40);
        serde_json::from_value(json!({
            "owner": "KeyChord", "name": slug, "slug": slug, "url": "https://example.com",
            "localAbspath": format!("/packages/{slug}/{revision}"), "headShortSha": null,
            "preRelease": pre_release,
        }))
        .unwrap()
    }

    #[test]
    fn a_stuck_item_holds_up_only_itself_and_results_keep_their_order() {
        let others = std::sync::Barrier::new(2);
        let left = AtomicUsize::new(8);
        let results = map_parallel(&(0..9).collect::<Vec<_>>(), 2, |item| {
            if *item == 0 {
                // Returns only once every other one is done.
                others.wait();
            } else if left.fetch_sub(1, Ordering::SeqCst) == 1 {
                others.wait();
            }
            item * 10
        });
        assert_eq!(results, (0..9).map(|item| item * 10).collect::<Vec<_>>());
        assert!(map_parallel(&[] as &[u8], 4, |item| *item).is_empty());
    }

    #[test]
    fn an_update_never_undoes_what_changed_during_its_download() {
        let from = repo("menu", 'a', false);
        let next = repo("menu", 'b', false);
        for current in [
            None,
            Some(repo("menu", 'c', false)),
            Some(repo("menu", 'a', true)),
        ] {
            let mut repos: HashMap<_, _> = current
                .clone()
                .into_iter()
                .map(|repo| (repo.slug.clone(), repo))
                .collect();
            assert!(replace_unchanged(&mut repos, &from, next.clone()).is_none());
            assert_eq!(
                repos.get("menu").map(|repo| &repo.local_abspath),
                current.as_ref().map(|repo| &repo.local_abspath)
            );
        }
        let mut repos = HashMap::from([("menu".to_owned(), from.clone())]);
        assert!(replace_unchanged(&mut repos, &from, next.clone()).is_some());
        assert_eq!(repos["menu"].local_abspath, next.local_abspath);
    }

    #[test]
    fn saving_keeps_entries_of_a_newer_chord_and_drops_removed_ones() {
        let mut values = JsonValues::from([
            ("future".to_owned(), json!({ "kind": "next" })),
            ("gone".to_owned(), serde_json::to_value(repo("gone", 'a', false)).unwrap()),
            // Saved under a name other than its slug.
            ("Old-Key".to_owned(), serde_json::to_value(repo("menu", 'a', false)).unwrap()),
        ]);
        let mut repos = saved_repos(&values);
        assert_eq!(repos.len(), 2);
        repos.remove("gone");
        write_repos(&mut values, &repos).unwrap();
        assert_eq!(values.keys().collect::<Vec<_>>(), ["future", "menu"]);
    }
}
