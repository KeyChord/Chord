use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Find chords-* packages below a folder that holds several, such as a checkout of a package
/// monorepo linked into `~/.chord/packages`, without descending into package contents.
pub fn discover_monorepo_packages(root: &Path) -> Result<Vec<PathBuf>> {
    ensure!(root.is_dir(), "{} is not a monorepo folder", root.display());
    let mut paths = Vec::new();
    let mut entries = WalkDir::new(root).min_depth(1).into_iter();
    while let Some(entry) = entries.next() {
        let entry = entry.with_context(|| format!("Cannot read monorepo {}", root.display()))?;
        if !entry.file_type().is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if name.starts_with('.') || matches!(name.as_ref(), "node_modules" | "target") {
            entries.skip_current_dir();
        } else if name.starts_with("chords-") && is_package_root(entry.path()) {
            paths.push(entry.into_path());
            // Vendored packages belong to this package, not to the monorepo.
            entries.skip_current_dir();
        }
    }
    paths.sort();
    Ok(paths)
}

pub(super) fn is_package_root(path: &Path) -> bool {
    path.join("package.json").is_file()
        || ["chords", "js", "bin"]
            .iter()
            .any(|dir| path.join(dir).is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let root =
                std::env::temp_dir().join(format!("chord-monorepo-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&root).unwrap();
            Self(fs::canonicalize(root).unwrap())
        }
        fn package(&self, folder: &str, name: &str) -> PathBuf {
            let path = self.0.join(folder);
            fs::create_dir_all(path.join("chords")).unwrap();
            fs::write(
                path.join("package.json"),
                serde_json::json!({"name": name}).to_string(),
            )
            .unwrap();
            path
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn monorepo_discovers_matching_directories_at_the_root_and_nested() {
        let fixture = Fixture::new();
        let first = fixture.package("chords-a", "@test/a");
        let last = fixture.package("chords-z", "@test/z");
        fixture.package("utility", "@test/ignored");
        let nested = fixture.package("group/deeper/chords-nested", "@test/nested");
        let legacy = fixture.package("packages/chords-legacy", "@test/legacy");
        fs::write(fixture.0.join("chords-file"), "not a folder").unwrap();
        assert_eq!(
            discover_monorepo_packages(&fixture.0).unwrap(),
            vec![first, last, nested, legacy]
        );
    }

    #[test]
    fn monorepo_ignores_vendored_packages_dependencies_and_build_outputs() {
        let fixture = Fixture::new();
        let package = fixture.package("chords-one", "@test/one");
        for folder in [
            "chords-one/chords/@test/chords-vendored",
            "node_modules/@test/chords-dependency",
            "group/node_modules/chords-dependency",
            "target/chords-build",
            ".git/chords-metadata",
            ".jj/chords-metadata",
            ".moon/cache/states/chords-one",
            "group/.build/checkouts/chords-one",
            "node_modules/.cache/chord/native/chords-one",
        ] {
            fixture.package(folder, "@test/one");
        }
        assert_eq!(
            discover_monorepo_packages(&fixture.0).unwrap(),
            vec![package]
        );
    }

    #[test]
    fn monorepo_ignores_leftover_folders_after_packages_move() {
        let fixture = Fixture::new();
        let package = fixture.package("@test/chords-one", "@test/one");
        fs::create_dir_all(fixture.0.join("packages/chords-one/.build/index-build")).unwrap();
        fs::create_dir_all(fixture.0.join("chords-empty")).unwrap();
        fs::create_dir_all(fixture.0.join(".moon/cache/states/chords-one")).unwrap();
        assert_eq!(
            discover_monorepo_packages(&fixture.0).unwrap(),
            vec![package]
        );
    }

    #[test]
    fn monorepo_supports_manifest_only_and_manifestless_packages() {
        let fixture = Fixture::new();
        let manifest = fixture.package("chords-manifest", "@test/manifest");
        fs::remove_dir(manifest.join("chords")).unwrap();
        for dir in ["chords", "js", "bin"] {
            fs::create_dir_all(fixture.0.join(format!("chords-{dir}/{dir}"))).unwrap();
        }
        // A matching container without package contents must not hide nested packages.
        let nested = fixture.package("chords-container/group/chords-nested", "@test/nested");
        assert_eq!(
            discover_monorepo_packages(&fixture.0).unwrap(),
            vec![
                fixture.0.join("chords-bin"),
                fixture.0.join("chords-chords"),
                nested,
                fixture.0.join("chords-js"),
                manifest,
            ]
        );
    }

    #[test]
    fn monorepo_rejects_missing_roots() {
        let fixture = Fixture::new();
        assert!(discover_monorepo_packages(&fixture.0).unwrap().is_empty());
        fs::remove_dir_all(&fixture.0).unwrap();
        assert!(discover_monorepo_packages(&fixture.0).is_err());
    }
}
