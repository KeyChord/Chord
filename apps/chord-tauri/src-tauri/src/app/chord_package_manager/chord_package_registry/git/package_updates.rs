use crate::state::{GitRepo, installed_revision};
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A package repository releases by pushing its `production` branch. Its `staging` branch holds
/// pre-releases, which only installs that opted in follow. A repository with neither stays at
/// the commit it was installed at.
pub const PRODUCTION_BRANCH: &str = "refs/heads/production";
pub const STAGING_BRANCH: &str = "refs/heads/staging";
pub const RELEASE_BRANCHES: [&str; 2] = [PRODUCTION_BRANCH, STAGING_BRANCH];

/// The commit an install should be at, given the release branches its repository has (by full
/// ref name). Pre-releases follow `staging`, which a release passes through first, and fall back
/// to `production` in a repository without one.
pub fn release_revision(branches: &HashMap<String, String>, pre_release: bool) -> Option<&str> {
    pre_release
        .then(|| branches.get(STAGING_BRANCH))
        .flatten()
        .or_else(|| branches.get(PRODUCTION_BRANCH))
        .map(String::as_str)
}

/// An installed repository whose release branches an update check looks up.
#[derive(Debug)]
pub struct UpdateCandidate {
    pub slug: String,
    pub url: String,
    /// The installed checkout, whose configuration the lookup uses.
    pub checkout: PathBuf,
    pub installed_rev: String,
    pub pre_release: bool,
}

impl UpdateCandidate {
    /// The release to move to, if the repository has one other than the installed commit.
    pub fn update_to(&self, branches: &HashMap<String, String>) -> Option<String> {
        release_revision(branches, self.pre_release)
            .filter(|rev| *rev != self.installed_rev)
            .map(str::to_owned)
    }
}

/// Every installed repository, except one linked to a local folder, which runs from that folder.
pub fn plan_update_check(repos: &HashMap<String, GitRepo>) -> Vec<UpdateCandidate> {
    let mut repos = repos.values().collect::<Vec<_>>();
    repos.sort_by(|a, b| a.slug.cmp(&b.slug));
    repos
        .into_iter()
        .filter(|repo| repo.linked_local_path.is_none())
        .filter_map(|repo| {
            Some(UpdateCandidate {
                slug: repo.slug.clone(),
                url: repo.url.clone(),
                checkout: repo.local_abspath.clone(),
                installed_rev: installed_revision(repo)?,
                pre_release: repo.pre_release,
            })
        })
        .collect()
}

/// A repository an update moved to another checkout.
#[derive(Debug, Clone)]
pub struct MovedRepo {
    pub slug: String,
    pub from: PathBuf,
    pub to: PathBuf,
}

/// Why this Chord can't load the chords files in `checkout`, if one has a `[meta] chord`
/// requirement it doesn't meet. An update to such a release waits for Chord to be updated
/// instead of dropping the chords the installed commit has.
pub fn unmet_chord_requirement(checkout: &Path) -> Result<Option<String>> {
    let chord = semver::Version::parse(env!("CARGO_PKG_VERSION"))
        .context("Chord's own version is not semver")?;
    unmet_requirement(checkout, &chord)
}

fn unmet_requirement(checkout: &Path, chord: &semver::Version) -> Result<Option<String>> {
    let release = semver::Version::new(chord.major, chord.minor, chord.patch);
    let files = walkdir::WalkDir::new(checkout)
        .into_iter()
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            !(entry.depth() > 0 && (name.starts_with('.') || name == "node_modules"))
        })
        .filter_map(Result::ok)
        .filter(|entry| {
            entry.file_type().is_file()
                && entry.path().extension().is_some_and(|ext| ext == "toml")
                && entry
                    .path()
                    .strip_prefix(checkout)
                    .is_ok_and(|path| path.components().any(|part| part.as_os_str() == "chords"))
        });
    for entry in files {
        let Ok(contents) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        // A file that doesn't parse fails to load whichever commit it's in.
        let Ok(table) = contents.parse::<toml::Table>() else {
            continue;
        };
        let Some(requirement) = table
            .get("meta")
            .and_then(|meta| meta.get("chord"))
            .and_then(|value| value.as_str())
        else {
            continue;
        };
        if let Ok(parsed) = semver::VersionReq::parse(requirement)
            && !parsed.matches(&release)
        {
            return Ok(Some(format!(
                "{} requires Chord {requirement}, but this is Chord {chord}",
                entry
                    .path()
                    .strip_prefix(checkout)
                    .unwrap_or(entry.path())
                    .display()
            )));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rev(c: char) -> String {
        c.to_string().repeat(40)
    }

    fn repo(name: &str, at: char, pre_release: bool) -> GitRepo {
        let slug = format!("KeyChord/{name}");
        let mut repo: GitRepo = serde_json::from_value(serde_json::json!({
            "owner": "KeyChord", "name": name, "slug": slug,
            "url": format!("https://github.com/{slug}"),
            "localAbspath": format!("/packages/keychord/{}/{}", name.to_ascii_lowercase(), rev(at)),
            "headShortSha": null,
        }))
        .unwrap();
        repo.pre_release = pre_release;
        repo
    }

    fn branches(production: Option<char>, staging: Option<char>) -> HashMap<String, String> {
        [(PRODUCTION_BRANCH, production), (STAGING_BRANCH, staging)]
            .into_iter()
            .filter_map(|(name, at)| Some((name.to_owned(), rev(at?))))
            .collect()
    }

    #[test]
    fn every_unlinked_repository_is_checked_including_pinned_built_in_ones() {
        let mut linked = repo("chords-linked", 'a', false);
        linked.linked_local_path = Some("/my checkout".into());
        let mut pinned = repo("chords-menu", 'a', false);
        pinned.pinned_rev = Some(rev('a'));
        let repos = [pinned, repo("chords-raycast", 'b', true), linked]
            .into_iter()
            .map(|repo| (repo.slug.clone(), repo))
            .collect();
        let plan = plan_update_check(&repos);
        assert_eq!(
            plan.iter()
                .map(|c| (c.slug.as_str(), c.installed_rev.clone(), c.pre_release))
                .collect::<Vec<_>>(),
            [
                ("KeyChord/chords-menu", rev('a'), false),
                ("KeyChord/chords-raycast", rev('b'), true),
            ]
        );
        assert_eq!(
            plan[1].checkout,
            PathBuf::from(format!("/packages/keychord/chords-raycast/{}", rev('b')))
        );
    }

    #[test]
    fn releases_follow_production_and_pre_releases_follow_staging() {
        let release = &plan_update_check(
            &[repo("chords-x", 'a', false)]
                .into_iter()
                .map(|repo| (repo.slug.clone(), repo))
                .collect(),
        )[0];
        assert_eq!(
            release.update_to(&branches(Some('b'), Some('c'))),
            Some(rev('b'))
        );
        assert_eq!(release.update_to(&branches(Some('a'), Some('c'))), None);
        assert_eq!(release.update_to(&branches(None, Some('c'))), None);
        assert_eq!(release.update_to(&branches(None, None)), None);

        let pre_release = UpdateCandidate {
            pre_release: true,
            ..plan_update_check(
                &[repo("chords-x", 'a', false)]
                    .into_iter()
                    .map(|repo| (repo.slug.clone(), repo))
                    .collect(),
            )
            .remove(0)
        };
        assert_eq!(
            pre_release.update_to(&branches(Some('b'), Some('c'))),
            Some(rev('c'))
        );
        // Without a staging branch, a pre-release install gets the release.
        assert_eq!(
            pre_release.update_to(&branches(Some('b'), None)),
            Some(rev('b'))
        );
    }

    #[test]
    fn a_release_needing_a_newer_chord_is_found_in_any_chords_folder() {
        let root = std::env::temp_dir().join(format!("chord-requirement-{}", uuid::Uuid::new_v4()));
        let nested = root.join("@keychord/chords-x/chords/com/apple/finder");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(root.join("node_modules/dep/chords")).unwrap();
        std::fs::write(
            root.join("node_modules/dep/chords/macos.toml"),
            "[meta]\nchord = '>=99'\n",
        )
        .unwrap();
        std::fs::write(nested.join("macos.toml"), "[meta]\nchord = '>=0.4'\n").unwrap();
        let version = |v: &str| semver::Version::parse(v).unwrap();

        assert_eq!(unmet_requirement(&root, &version("0.4.2")).unwrap(), None);
        // A pre-release build of a version counts as that version.
        assert_eq!(
            unmet_requirement(&root, &version("0.4.0-beta.1")).unwrap(),
            None
        );
        assert_eq!(
            unmet_requirement(&root, &version("0.3.9"))
                .unwrap()
                .as_deref(),
            Some(
                "@keychord/chords-x/chords/com/apple/finder/macos.toml requires Chord >=0.4, \
                 but this is Chord 0.3.9"
            )
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
