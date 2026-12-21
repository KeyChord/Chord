use super::GitReposStore;
use crate::app::AppHandleExt;
use crate::app::chord_package_manager::chord_package_registry::PackageStore;
use crate::app::state::AppSingleton;
use crate::git::GitHubRepoRef;
use crate::models::RawChordPackage;
use crate::state::{GitRepo, GitReposObservable, GitReposState, Observable};
use anyhow::Result;
use nject::injectable;
use std::collections::HashMap;
use std::fs;
use tauri::{AppHandle, Manager};

#[injectable]
pub struct GitChordPackageRegistry {
    pub git_repos_store: GitReposStore,
    handle: AppHandle,
}

impl GitChordPackageRegistry {
    pub(in crate::app::chord_package_manager) fn init(&self) -> Result<()> {
        self.git_repos_store.init()
    }

    /// Every installed repository's package, with the repository (slug) it came from.
    pub fn import_packages(&self) -> Result<RepoPackages> {
        let repos = self.git_repos_store.repos()?;
        import_repo_packages(&PackageStore::for_app(&self.handle)?, repos.values().collect())
    }
}

/// Packages by name, and the repository (slug) each came from.
pub type RepoPackages = (HashMap<String, RawChordPackage>, HashMap<String, String>);

fn import_repo_packages(store: &PackageStore, mut repos: Vec<&GitRepo>) -> Result<RepoPackages> {
    let mut packages = HashMap::new();
    let mut sources = HashMap::new();
    // Stable precedence within a source tier, independent of HashMap iteration order.
    repos.sort_by(|a, b| a.slug.cmp(&b.slug));
    for repo in repos {
        let path = &repo.local_abspath;
        if !store.contains(path) {
            log::warn!(
                "Skipping {}: its checkout has not been migrated into ~/.chord/packages",
                repo.slug
            );
            continue;
        }
        let Ok(mut package) = store
            .import_package(path)
            .inspect_err(|e| log::warn!("skipping repo {} because of import error: {e}", repo.slug))
        else {
            continue;
        };
        if is_official_repo(&repo.slug) && package.package_name().starts_with("@keychord/") {
            match store.mount_official(&package.root) {
                Ok(root) => package.root = root,
                Err(error) => {
                    log::warn!("Skipping {}: {error:#}", repo.slug);
                    continue;
                }
            }
        }
        sources.insert(package.package_name(), repo.slug.clone());
        packages.insert(package.package_name(), package);
    }
    Ok((packages, sources))
}

pub(super) fn is_official_repo(slug: &str) -> bool {
    // The official GitHub organization owns the mirrors, including internal packages
    // that are not listed in Browse. A third party's manifest cannot claim this origin.
    GitHubRepoRef::parse(slug).is_ok_and(|repo| {
        let name = repo.name.to_ascii_lowercase();
        repo.owner.eq_ignore_ascii_case("keychord") && (name == "chords" || name.starts_with("chords-"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn repo(slug: &str, root: &Path) -> GitRepo {
        serde_json::from_value(serde_json::json!({
            "owner": "test", "name": slug, "slug": slug, "url": "https://github.com/test/example",
            "localAbspath": root, "headShortSha": null, "pinnedRev": null
        }))
        .unwrap()
    }

    #[test]
    fn official_downloads_use_the_trusted_namespace_and_remember_their_repository() {
        let fixture = Fixture(std::env::temp_dir().join(format!("chord-official-source-{}", uuid::Uuid::new_v4())));
        let store = PackageStore::new(fixture.0.join("packages"));
        let remote = store.root.join(".sources/github.com/keychord/chords-menu/revision");
        fs::create_dir_all(&remote).unwrap();
        fs::write(remote.join("package.json"), r#"{"name":"@keychord/chords-menu"}"#).unwrap();
        let official = repo("keychord/chords-menu", &remote);
        let (packages, sources) = import_repo_packages(&store, vec![&official]).unwrap();
        let package = &packages["@keychord/chords-menu"];
        assert!(store.is_official_root(&package.root));
        assert_eq!(fs::canonicalize(&package.root).unwrap(), fs::canonicalize(&remote).unwrap());
        assert_eq!(sources["@keychord/chords-menu"], "keychord/chords-menu");
        let impersonator = repo("someone/chords-menu", &remote);
        let (packages, _) = import_repo_packages(&store, vec![&impersonator]).unwrap();
        assert!(!store.is_official_root(&packages["@keychord/chords-menu"].root));
        for official in ["KeyChord/chords", "KEYCHORD/CHORDS-CHORD", "keychord/chords-os", "keychord/chords-vscode", "keychord/chords-tray", "keychord/chords-commands"] {
            assert!(is_official_repo(official), "{official}");
        }
        assert!(!is_official_repo("other/chords-chord"));
        assert!(!is_official_repo("keychord/not-an-official-package"));
    }

    #[test]
    fn an_unmigrated_download_is_never_loaded_from_the_old_cache() {
        let root = std::env::temp_dir().join(format!("chord-old-cache-{}", uuid::Uuid::new_v4()));
        let fixture = Fixture(root);
        let old_cache = fixture.0.join("old-cache");
        fs::create_dir_all(&old_cache).unwrap();
        fs::write(
            old_cache.join("package.json"),
            r#"{"name":"test-old-cache"}"#,
        )
        .unwrap();
        let store = PackageStore::new(fixture.0.join("packages"));
        let remote = repo("test/old-cache", &old_cache);
        assert!(import_repo_packages(&store, vec![&remote]).unwrap().0.is_empty());
        assert!(!store.root.exists());
    }
}
