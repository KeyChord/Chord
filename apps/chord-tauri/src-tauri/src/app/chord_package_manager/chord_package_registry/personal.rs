use super::{PackageStore, is_hidden_entry};
use crate::models::{ParsedChordsFile, RawChordPackage, RawChordsFile};
use anyhow::Context;
use nject::injectable;
use serde::Serialize;
use specta::Type;
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use tauri::{AppHandle, Manager};
use typeshare::typeshare;
use walkdir::WalkDir;

/// Chord creates this package when it is missing, so there is always a place for new chords.
pub const DEFAULT_PERSONAL_PACKAGE: &str = "default";
#[cfg(target_os = "macos")]
const GLOBAL_CHORDS_FILE: &str = "chords/macos.toml";
#[cfg(target_os = "linux")]
const GLOBAL_CHORDS_FILE: &str = "chords/linux.toml";
#[cfg(windows)]
const GLOBAL_CHORDS_FILE: &str = "chords/windows.toml";

/// The file every new personal package starts with.
const STARTER_PATHSLUG: &str = GLOBAL_CHORDS_FILE;

#[cfg(target_os = "macos")]
const STARTER_EXAMPLES: &str = r#"#   "/n" = { name = "Notes", shell = "open -a Notes" }
#   "/t" = { name = "Terminal", shell = "open -a Terminal" }"#;
#[cfg(target_os = "linux")]
const STARTER_EXAMPLES: &str = r#"#   "/h" = { name = "Home folder", shell = "xdg-open ~" }
#   "/d" = { name = "Downloads", shell = "xdg-open ~/Downloads" }"#;
#[cfg(windows)]
const STARTER_EXAMPLES: &str = r#"#   "/n" = { name = "Notepad", shell = "start notepad" }
#   "/t" = { name = "Command Prompt", shell = "start cmd" }"#;

fn starter_contents(dirname: &str) -> String {
    format!(
        r#"# Your personal chords. When a chord here uses the same keys as a chord from
# another package, this one runs.
#
# Chords that start with a symbol or a digit from 1 to 9 work in every app, for example:
{STARTER_EXAMPLES}
#
# Chords for a single app go in chords/<application ID, with / for .>/<platform>.toml,
# using the same filename as this file.
name = "{dirname}"

[chords]
"?/" = {{ name = "My chords" }}
"#
    )
}

/// One folder in `~/.chord/packages`, as the last reload saw it.
#[typeshare]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalPackageState {
    pub dirname: String,
    /// The name the package loaded under: its `package.json` name, else the folder name.
    pub name: Option<String>,
    /// Why the folder could not be loaded at all. Problems in single files are reported with
    /// the other packages' load errors, under `name`.
    pub error: Option<String>,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PersonalPackages {
    /// `~/.chord/packages`.
    pub root: String,
    /// Package folders, sorted by name, which is also their priority order.
    pub packages: Vec<PersonalPackageFiles>,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PersonalPackageFiles {
    pub dirname: String,
    pub path: String,
    /// Chords files relative to the package root (`chords/…`), sorted, with `/` separators on
    /// every platform.
    pub files: Vec<String>,
}

/// A problem that keeps a chords file from loading. Offsets count UTF-16 code units, as
/// JavaScript strings do, and are present when the problem has a location in the file.
#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChordsFileProblem {
    pub message: String,
    pub from: Option<u32>,
    pub to: Option<u32>,
}

/// The user's own chord packages: every folder in `~/.chord/packages`. They load after every
/// other source, so they override packages of the same name, and their chords take precedence
/// in each scope.
///
/// A folder there that is not a package itself but holds `chords-*` packages, usually a link to
/// a checkout of a package monorepo, adds each of those packages. They are listed with the
/// other installed packages rather than as the user's own.
#[injectable]
pub struct PersonalPackageRegistry {
    handle: AppHandle,
}

impl PersonalPackageRegistry {
    pub fn packages_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(PackageStore::for_app(&self.handle)?.root)
    }

    pub fn ensure_default_package(&self) -> anyhow::Result<()> {
        let dir = self.packages_dir()?;
        if dir.join(DEFAULT_PERSONAL_PACKAGE).exists() {
            return Ok(());
        }
        self.create_package(DEFAULT_PERSONAL_PACKAGE)
    }

    pub fn import_packages(
        &self,
    ) -> anyhow::Result<(HashMap<String, RawChordPackage>, Vec<PersonalPackageState>)> {
        Ok(import_packages(&self.packages_dir()?))
    }

    pub fn list(&self) -> anyhow::Result<PersonalPackages> {
        list(&self.packages_dir()?)
    }

    pub fn package_root(&self, dirname: &str) -> anyhow::Result<PathBuf> {
        package_root(&self.packages_dir()?, dirname)
    }

    pub fn create_package(&self, dirname: &str) -> anyhow::Result<()> {
        let dir = self.packages_dir()?;
        create_package(&dir, dirname)?;
        use crate::app::AppHandleExt;
        self.handle
            .app_state()
            .chord_package_manager()
            .registry
            .trust
            .approve_created_package(&dir.join(dirname))
    }

    pub fn read_file(&self, dirname: &str, pathslug: &str) -> anyhow::Result<String> {
        read_file(&self.package_root(dirname)?, pathslug)
    }

    /// Adds a chord that runs in every app to the starter package's chords file, without
    /// disturbing what is already in the file, including its comments.
    pub fn add_global_chord(&self, sequence: &str, name: &str, shell: &str) -> anyhow::Result<()> {
        add_global_chord(
            &self.package_root(DEFAULT_PERSONAL_PACKAGE)?,
            sequence,
            name,
            shell,
        )
    }

    pub fn save_file(
        &self,
        dirname: &str,
        pathslug: &str,
        contents: &str,
        expected: Option<&str>,
    ) -> anyhow::Result<()> {
        save_file(&self.package_root(dirname)?, pathslug, contents, expected)
    }

    pub fn delete_file(&self, dirname: &str, pathslug: &str) -> anyhow::Result<()> {
        delete_file(&self.package_root(dirname)?, pathslug)
    }
}

fn ensure_default_package(dir: &Path) -> anyhow::Result<()> {
    if dir.join(DEFAULT_PERSONAL_PACKAGE).exists() {
        return Ok(());
    }
    create_package(dir, DEFAULT_PERSONAL_PACKAGE)
}

/// Package folders in priority order: visible directories (or links to them), sorted by name.
fn package_dirnames(dir: &Path) -> anyhow::Result<Vec<String>> {
    let mut dirnames = Vec::new();
    match fs::read_dir(dir) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry?;
                let dirname = entry.file_name().to_string_lossy().into_owned();
                if !dirname.starts_with('.') && entry.path().is_dir() {
                    if dirname.starts_with('@') {
                        let children = match fs::read_dir(entry.path()) {
                            Ok(children) => children,
                            Err(error) => {
                                // One folder that can't be opened doesn't hide the others.
                                log::warn!("Skipping {}: {error}", entry.path().display());
                                continue;
                            }
                        };
                        for child in children.flatten() {
                            let name = child.file_name().to_string_lossy().into_owned();
                            if !name.starts_with('.') && child.path().is_dir() {
                                dirnames.push(format!("{dirname}/{name}"));
                            }
                        }
                    } else {
                        dirnames.push(dirname);
                    }
                }
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).with_context(|| format!("Failed to read {}", dir.display()));
        }
    }
    dirnames.sort();
    Ok(dirnames)
}

/// The packages a folder in `~/.chord/packages` holds when it is not a package itself, such as a
/// link to a monorepo checkout. `None` for a package, including an empty one.
fn collection_packages(root: &Path) -> Option<Vec<PathBuf>> {
    if super::is_package_root(root) {
        return None;
    }
    super::discover_monorepo_packages(root)
        .inspect_err(|error| {
            log::warn!("Cannot look for packages in {}: {error:#}", root.display())
        })
        .ok()
        .filter(|paths| !paths.is_empty())
}

/// A folder that fails to import is reported and skipped; it never keeps the others from
/// loading. When two folders load under the same name, the first in priority order wins.
fn import_packages(dir: &Path) -> (HashMap<String, RawChordPackage>, Vec<PersonalPackageState>) {
    let mut packages = HashMap::new();
    let mut loaded_from = HashMap::new();
    let mut states = Vec::new();
    let dirnames = match package_dirnames(dir) {
        Ok(dirnames) => dirnames,
        Err(error) => {
            log::warn!("Error listing personal chord packages: {error:#}");
            return (packages, states);
        }
    };
    let store = PackageStore::new(dir.to_path_buf());
    for dirname in dirnames {
        if let Some(paths) = collection_packages(&dir.join(&dirname)) {
            for path in paths {
                match store.import_package(&path) {
                    Ok(package) => {
                        let name = package.package_name();
                        if let Some(first) = loaded_from.get(&name) {
                            log::warn!(
                                "Skipping {}: {name} is already loaded from {first}",
                                path.display()
                            );
                        } else {
                            loaded_from.insert(name.clone(), path.display().to_string());
                            packages.insert(name, package);
                        }
                    }
                    Err(error) => {
                        log::warn!(
                            "Error importing chord package {}: {error:#}, skipping",
                            path.display()
                        );
                    }
                }
            }
            continue;
        }
        let (name, error) = match store.import_package(&dir.join(&dirname)) {
            Ok(package) => {
                let name = package.package_name();
                if let Some(first) = loaded_from.get(&name) {
                    let error = format!(
                        "{name} is already loaded from the {} folder; give this package a different name in its package.json",
                        first
                    );
                    (None, Some(error))
                } else {
                    loaded_from.insert(name.clone(), dirname.clone());
                    packages.insert(name.clone(), package);
                    (Some(name), None)
                }
            }
            Err(error) => (None, Some(format!("{error:#}"))),
        };
        if let Some(error) = &error {
            log::warn!("Error importing personal chord package {dirname}: {error}, skipping");
        }
        // Scoped packages are installed libraries, not folders managed by My Chords.
        if !dirname.starts_with('@') {
            states.push(PersonalPackageState {
                dirname,
                name,
                error,
            });
        }
    }
    (packages, states)
}

fn list(dir: &Path) -> anyhow::Result<PersonalPackages> {
    let mut packages = Vec::new();
    for dirname in package_dirnames(dir)? {
        let root = dir.join(&dirname);
        if dirname.starts_with('@') || collection_packages(&root).is_some() {
            continue;
        }
        packages.push(PersonalPackageFiles {
            files: chords_files(&root)?,
            path: root.display().to_string(),
            dirname,
        });
    }
    Ok(PersonalPackages {
        root: dir.display().to_string(),
        packages,
    })
}

/// Walks `chords/` as the loader does; only `.toml` files can be opened in the editor.
fn chords_files(root: &Path) -> anyhow::Result<Vec<String>> {
    let chords_dir = root.join("chords");
    let mut files = Vec::new();
    if !chords_dir.is_dir() {
        return Ok(files);
    }
    for entry in WalkDir::new(&chords_dir)
        .into_iter()
        .filter_entry(|entry| !is_hidden_entry(entry))
    {
        let path = entry?.into_path();
        if path.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension == "toml")
        {
            let components: Vec<_> = path
                .strip_prefix(root)?
                .components()
                .map(|component| component.as_os_str().to_string_lossy())
                .collect();
            files.push(components.join("/"));
        }
    }
    files.sort();
    Ok(files)
}

fn validate_dirname(dirname: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        dirname.len() <= 100
            && dirname
                .chars()
                .next()
                .is_some_and(|first| first.is_ascii_alphanumeric())
            && dirname
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')),
        "Package folder names start with a letter or digit and use only letters, digits, hyphens, underscores, and periods"
    );
    Ok(())
}

fn package_root(dir: &Path, dirname: &str) -> anyhow::Result<PathBuf> {
    validate_dirname(dirname)?;
    let root = dir.join(dirname);
    anyhow::ensure!(root.is_dir(), "{} does not exist", root.display());
    Ok(root)
}

fn create_package(dir: &Path, dirname: &str) -> anyhow::Result<()> {
    validate_dirname(dirname)?;
    fs::create_dir_all(dir).with_context(|| format!("Failed to create {}", dir.display()))?;
    let root = dir.join(dirname);
    // `create_dir` fails when the folder exists, so an existing package is never touched.
    fs::create_dir(&root).map_err(|error| match error.kind() {
        ErrorKind::AlreadyExists => anyhow::anyhow!("{} already exists", root.display()),
        _ => anyhow::Error::new(error).context(format!("Failed to create {}", root.display())),
    })?;
    save_file(&root, STARTER_PATHSLUG, &starter_contents(dirname), None)
}

fn read_file(root: &Path, pathslug: &str) -> anyhow::Result<String> {
    let path = chords_file_path(root, pathslug)?;
    fs::read_to_string(&path).with_context(|| format!("Failed to read {pathslug}"))
}

/// Starts the file again when the user has deleted it.
fn add_global_chord(root: &Path, sequence: &str, name: &str, shell: &str) -> anyhow::Result<()> {
    let current = match read_file(root, GLOBAL_CHORDS_FILE) {
        Ok(contents) => Some(contents),
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|error| error.kind() == ErrorKind::NotFound) =>
        {
            None
        }
        Err(error) => return Err(error),
    };
    let contents = current
        .clone()
        .unwrap_or_else(|| starter_contents(DEFAULT_PERSONAL_PACKAGE));
    let updated = insert_chord(&contents, sequence, name, shell)?;
    save_file(root, GLOBAL_CHORDS_FILE, &updated, current.as_deref())
}

/// The same checks the loader makes before compiling a chords file.
fn check_contents(contents: &str) -> anyhow::Result<()> {
    toml::from_str::<RawChordsFile>(contents)?;
    contents.parse::<ParsedChordsFile>()?;
    Ok(())
}

pub fn chords_file_problem(contents: &str) -> Option<ChordsFileProblem> {
    let error = check_contents(contents).err()?;
    let toml_error = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<toml::de::Error>());
    let span = toml_error.and_then(toml::de::Error::span);
    let utf16 = |byte: usize| {
        let byte = (0..=byte.min(contents.len()))
            .rev()
            .find(|&index| contents.is_char_boundary(index))
            .unwrap_or(0);
        contents[..byte].encode_utf16().count() as u32
    };
    Some(ChordsFileProblem {
        // A located TOML error's display repeats the source excerpt the editor already shows.
        message: match (toml_error, &span) {
            (Some(toml_error), Some(_)) => toml_error.message().trim().to_owned(),
            _ => format!("{error:#}"),
        },
        from: span.as_ref().map(|span| utf16(span.start)),
        to: span.as_ref().map(|span| utf16(span.end)),
    })
}

/// Whether a line opens the `[chords]` table, in any spelling TOML allows, such as
/// `[ chords ] # mine`.
fn is_chords_header(line: &str) -> bool {
    line.trim_start().starts_with('[')
        && line.parse::<toml::Table>().is_ok_and(|table| {
            table
                .get("chords")
                .and_then(toml::Value::as_table)
                .is_some_and(toml::Table::is_empty)
        })
}

/// Writes a chords file after checking that it would load. `expected` is the contents the
/// editor started from, or `None` to create a new file; a file that changed on disk since then
/// is not overwritten.
/// `contents` with a shell chord added to its `[chords]` table.
fn insert_chord(contents: &str, sequence: &str, name: &str, shell: &str) -> anyhow::Result<String> {
    let parsed: toml::Table = contents
        .parse()
        .context("Your chords file has a mistake in it")?;
    let taken = parsed
        .get("chords")
        .and_then(toml::Value::as_table)
        .is_some_and(|chords| chords.contains_key(sequence));
    anyhow::ensure!(!taken, "You already have a chord for {sequence}");

    let quote = |text: &str| toml::Value::String(text.to_owned()).to_string();
    let line = format!(
        "{} = {{ name = {}, shell = {} }}\n",
        quote(sequence),
        quote(name),
        quote(shell)
    );
    let mut updated = String::with_capacity(contents.len() + line.len() + 10);
    let mut inserted = false;
    for existing in contents.split_inclusive('\n') {
        updated.push_str(existing);
        if !inserted && is_chords_header(existing) {
            if !existing.ends_with('\n') {
                updated.push('\n');
            }
            updated.push_str(&line);
            inserted = true;
        }
    }
    if !inserted {
        if !updated.is_empty() && !updated.ends_with('\n') {
            updated.push('\n');
        }
        updated.push_str("\n[chords]\n");
        updated.push_str(&line);
    }
    updated
        .parse::<toml::Table>()
        .context("The new chord would break your chords file")?;
    Ok(updated)
}

fn save_file(
    root: &Path,
    pathslug: &str,
    contents: &str,
    expected: Option<&str>,
) -> anyhow::Result<()> {
    let path = chords_file_path(root, pathslug)?;
    check_contents(contents).with_context(|| format!("Invalid {pathslug}"))?;

    let current = match fs::read_to_string(&path) {
        Ok(current) => Some(current),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => {
            return Err(error).with_context(|| format!("Failed to read {pathslug}"));
        }
    };
    match (expected, current.as_deref()) {
        (None, Some(_)) => anyhow::bail!("{pathslug} already exists"),
        (Some(_), None) => anyhow::bail!("{pathslug} was deleted since you opened it"),
        (Some(expected), Some(current)) if expected != current => anyhow::bail!(
            "{pathslug} changed on disk since you opened it. Revert to load the new version."
        ),
        _ => {}
    }

    let parent = path.parent().context("chords file has no parent folder")?;
    fs::create_dir_all(parent).with_context(|| format!("Failed to create {}", parent.display()))?;
    crate::json_store::replace_file(&path, contents.as_bytes())
        .with_context(|| format!("Failed to write {pathslug}"))
}

fn delete_file(root: &Path, pathslug: &str) -> anyhow::Result<()> {
    let path = chords_file_path(root, pathslug)?;
    fs::remove_file(&path).with_context(|| format!("Failed to delete {pathslug}"))?;
    // Remove folders the file leaves empty, such as `com/apple/finder/`, but keep `chords/`.
    let chords_dir = root.join("chords");
    for folder in path.ancestors().skip(1) {
        if folder == chords_dir
            || !folder.starts_with(&chords_dir)
            || fs::remove_dir(folder).is_err()
        {
            break;
        }
    }
    Ok(())
}

/// Resolves a `chords/…/*.toml` path inside the package, rejecting anything that could escape
/// it or that the loader would not read as a chords file.
fn chords_file_path(root: &Path, pathslug: &str) -> anyhow::Result<PathBuf> {
    let relative = Path::new(pathslug);
    let mut components = relative.components();
    anyhow::ensure!(
        components.next() == Some(Component::Normal("chords".as_ref()))
            && components.clone().next().is_some()
            && components.all(|component| matches!(component, Component::Normal(_))),
        "{pathslug} must be a path inside chords/"
    );
    // The loader skips hidden entries, so a file saved under one would never load.
    anyhow::ensure!(
        relative
            .extension()
            .is_some_and(|extension| extension == "toml")
            && !relative
                .components()
                .any(|component| component.as_os_str().to_string_lossy().starts_with('.')),
        "{pathslug} must be a .toml file outside hidden folders, with a name that does not start with a dot"
    );
    Ok(root.join(relative))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary_dir() -> PathBuf {
        std::env::temp_dir().join(format!("chord-personal-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn the_default_package_is_created_once_and_never_replaced() {
        let dir = temporary_dir();
        assert!(import_packages(&dir).1.is_empty());
        assert!(list(&dir).unwrap().packages.is_empty());

        ensure_default_package(&dir).unwrap();
        let (packages, states) = import_packages(&dir);
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].name.as_deref(), Some(DEFAULT_PERSONAL_PACKAGE));
        assert!(
            packages[DEFAULT_PERSONAL_PACKAGE]
                .chords_files_contents
                .contains_key(Path::new(STARTER_PATHSLUG))
        );
        assert!(chords_file_problem(&starter_contents(DEFAULT_PERSONAL_PACKAGE)).is_none());

        let root = dir.join(DEFAULT_PERSONAL_PACKAGE);
        let starter = starter_contents(DEFAULT_PERSONAL_PACKAGE);
        let edited = "name = 'Mine'\n[chords]\n'/x' = { name = 'X', shell = 'true' }\n";
        save_file(&root, STARTER_PATHSLUG, edited, Some(&starter)).unwrap();
        ensure_default_package(&dir).unwrap();
        assert!(create_package(&dir, DEFAULT_PERSONAL_PACKAGE).is_err());
        assert_eq!(read_file(&root, STARTER_PATHSLUG).unwrap(), edited);

        // Deleting the starter file is the user's choice too.
        delete_file(&root, STARTER_PATHSLUG).unwrap();
        ensure_default_package(&dir).unwrap();
        assert!(list(&dir).unwrap().packages[0].files.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_visible_folder_loads_in_name_order_and_broken_ones_are_reported() {
        let dir = temporary_dir();
        for dirname in ["work", "default", "alpha"] {
            create_package(&dir, dirname).unwrap();
        }
        fs::create_dir_all(dir.join(".hidden/chords")).unwrap();
        fs::write(dir.join("notes.txt"), "not a package").unwrap();
        // Two folders claiming one name: the first in priority order keeps it.
        fs::write(dir.join("work/package.json"), r#"{"name":"alpha"}"#).unwrap();
        fs::create_dir_all(dir.join("broken/chords")).unwrap();
        fs::write(dir.join("broken/chords/macos.toml"), [0xff, 0xfe]).unwrap();

        let (packages, states) = import_packages(&dir);
        let dirnames: Vec<_> = states.iter().map(|state| state.dirname.as_str()).collect();
        assert_eq!(dirnames, ["alpha", "broken", "default", "work"]);
        assert_eq!(packages.len(), 2);
        assert_eq!(packages["alpha"].root, dir.join("alpha"));
        assert!(states[1].name.is_none() && states[1].error.is_some());
        assert!(states[3].name.is_none());
        assert!(
            states[3]
                .error
                .as_deref()
                .unwrap()
                .contains("alpha is already loaded from the alpha folder")
        );

        let listed = list(&dir).unwrap();
        assert_eq!(listed.packages.len(), 4);
        assert_eq!(listed.packages[2].files, vec![STARTER_PATHSLUG]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn scoped_packages_are_discovered_but_are_not_personal_editor_folders() {
        let dir = temporary_dir();
        create_package(&dir, "default").unwrap();
        for (path, name) in [
            ("@keychord/chords-test", "@keychord/test"),
            ("@thirdparty/test", "@thirdparty/test"),
        ] {
            fs::create_dir_all(dir.join(path)).unwrap();
            fs::write(
                dir.join(path).join("package.json"),
                serde_json::json!({"name": name}).to_string(),
            )
            .unwrap();
        }
        fs::create_dir_all(dir.join("@keychord/.managed/stale")).unwrap();
        let (packages, states) = import_packages(&dir);
        assert_eq!(packages.len(), 3);
        assert!(packages.contains_key("@keychord/test"));
        assert!(packages.contains_key("@thirdparty/test"));
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].dirname, "default");
        assert_eq!(list(&dir).unwrap().packages.len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_monorepo_adds_each_of_its_packages_but_no_personal_folder() {
        let dir = temporary_dir();
        create_package(&dir, "default").unwrap();
        let checkout = temporary_dir();
        for (folder, name) in [
            ("@keychord/chords-one", "@keychord/chords-one"),
            ("group/chords-two", "@test/two"),
            ("chords-clash", "@keychord/chords-one"),
        ] {
            fs::create_dir_all(checkout.join(folder).join("chords")).unwrap();
            fs::write(
                checkout.join(folder).join("package.json"),
                serde_json::json!({ "name": name }).to_string(),
            )
            .unwrap();
        }
        fs::create_dir_all(checkout.join("node_modules/chords-dependency/chords")).unwrap();
        std::os::unix::fs::symlink(&checkout, dir.join("development")).unwrap();
        // An empty folder is still the user's own package, waiting for its first chords file.
        fs::create_dir_all(dir.join("empty")).unwrap();

        let (packages, states) = import_packages(&dir);
        let dirnames: Vec<_> = states.iter().map(|state| state.dirname.as_str()).collect();
        assert_eq!(dirnames, ["default", "empty"]);
        assert_eq!(packages.len(), 4);
        // Read through the link, so the package is found in `~/.chord/packages`.
        assert_eq!(
            packages["@keychord/chords-one"].root,
            dir.join("development/@keychord/chords-one")
        );
        assert_eq!(
            packages["@test/two"].root,
            dir.join("development/group/chords-two")
        );
        let listed: Vec<_> = list(&dir)
            .unwrap()
            .packages
            .into_iter()
            .map(|package| package.dirname)
            .collect();
        assert_eq!(listed, ["default", "empty"]);
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(checkout).unwrap();
    }

    #[test]
    fn package_and_file_paths_must_stay_inside_the_packages_folder() {
        let dir = temporary_dir();
        create_package(&dir, "default").unwrap();
        for dirname in ["", "..", ".hidden", "a/b", "-x", "with space", "missing"] {
            assert!(package_root(&dir, dirname).is_err(), "{dirname:?}");
        }
        for dirname in ["..", ".chord", "a/b"] {
            assert!(create_package(&dir, dirname).is_err(), "{dirname:?}");
        }
        let root = package_root(&dir, "default").unwrap();
        for pathslug in [
            "macos.toml",
            "chords",
            "chords/../macos.toml",
            "/chords/macos.toml",
            "js/macos.toml",
            "chords/macos.js",
            "chords/.hidden.toml",
            "chords/.git/macos.toml",
        ] {
            assert!(chords_file_path(&root, pathslug).is_err(), "{pathslug}");
        }
        assert_eq!(
            chords_file_path(&root, "chords/com/apple/finder/macos.toml").unwrap(),
            root.join("chords/com/apple/finder/macos.toml")
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saving_checks_contents_and_refuses_to_overwrite_newer_changes() {
        let dir = temporary_dir();
        create_package(&dir, "default").unwrap();
        let root = dir.join("default");
        let app = "chords/com/apple/finder/macos.toml";
        let contents =
            "name = 'Finder'\n[chords]\ngd = { name = 'Downloads', shortcut = 'opt+cmd+l' }\n";
        save_file(&root, app, contents, None).unwrap();
        assert!(
            save_file(&root, app, contents, None)
                .unwrap_err()
                .to_string()
                .contains("already exists")
        );

        for invalid in [
            "[chords",
            "[chords]\n",
            "name = 'x'\n[chords]\n'0x' = { name = 'x', shell = 'true' }",
        ] {
            assert!(
                save_file(&root, app, invalid, Some(contents)).is_err(),
                "{invalid}"
            );
        }
        assert_eq!(read_file(&root, app).unwrap(), contents);

        let external = format!("{contents}# edited elsewhere\n");
        fs::write(root.join(app), &external).unwrap();
        let error = save_file(&root, app, contents, Some(contents)).unwrap_err();
        assert!(error.to_string().contains("changed on disk"), "{error}");
        assert_eq!(read_file(&root, app).unwrap(), external);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn problems_point_at_their_location_in_utf16_offsets() {
        // `é` is two UTF-8 bytes but one UTF-16 code unit.
        let contents = "name = 'é'\n[chords\n";
        let problem = chords_file_problem(contents).unwrap();
        let start = contents.find("[chords").unwrap() - 1;
        assert!(
            problem.from.unwrap() as usize >= start,
            "{:?}",
            problem.from
        );
        assert!(problem.to.unwrap() <= contents.encode_utf16().count() as u32);
        assert!(
            !problem.message.contains("TOML parse error at line"),
            "{}",
            problem.message
        );

        // Chord's own rules have no location in the file.
        let reserved = "name = 'x'\n[chords]\n'0x' = { name = 'x', shell = 'true' }\n";
        let problem = chords_file_problem(reserved).unwrap();
        assert!(
            problem.message.contains("0 prefix is reserved"),
            "{}",
            problem.message
        );
        assert!(problem.from.is_none());

        let missing_name = chords_file_problem("[chords]\n").unwrap();
        assert!(
            missing_name.message.contains("name"),
            "{}",
            missing_name.message
        );
    }

    #[test]
    fn adding_a_chord_starts_a_deleted_file_again() {
        let dir = temporary_dir();
        create_package(&dir, DEFAULT_PERSONAL_PACKAGE).unwrap();
        let root = dir.join(DEFAULT_PERSONAL_PACKAGE);
        delete_file(&root, GLOBAL_CHORDS_FILE).unwrap();
        add_global_chord(&root, "/s", "Safari", "open").unwrap();
        add_global_chord(&root, "/t", "Terminal", "open").unwrap();
        let contents = read_file(&root, GLOBAL_CHORDS_FILE).unwrap();
        let parsed: toml::Table = contents.parse().unwrap();
        assert_eq!(parsed["chords"]["/s"]["name"].as_str(), Some("Safari"));
        assert_eq!(parsed["chords"]["/t"]["name"].as_str(), Some("Terminal"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn inserting_a_chord_keeps_comments_and_goes_under_the_table() {
        let starter = "# My chords\nname = \"default\"\n\n[chords]\n# Keep me\n";
        let updated = insert_chord(starter, "/s", "Safari", "open -b com.apple.Safari").unwrap();
        assert_eq!(
            updated,
            "# My chords\nname = \"default\"\n\n[chords]\n\"/s\" = { name = \"Safari\", shell = \"open -b com.apple.Safari\" }\n# Keep me\n"
        );
    }

    #[test]
    fn inserting_a_chord_adds_the_table_when_it_is_missing() {
        let updated = insert_chord("name = \"default\"", "/s", "Safari", "open").unwrap();
        let parsed: toml::Table = updated.parse().unwrap();
        assert_eq!(parsed["chords"]["/s"]["name"].as_str(), Some("Safari"));
    }

    #[test]
    fn inserting_a_chord_finds_the_table_however_its_header_is_written() {
        for header in [
            "[chords] # mine",
            "[ chords ]",
            "  [chords]",
            "[\"chords\"]",
        ] {
            let contents = format!("name = \"default\"\n{header}\n");
            let updated = insert_chord(&contents, "/s", "Safari", "open").unwrap();
            assert_eq!(
                updated,
                format!("{contents}\"/s\" = {{ name = \"Safari\", shell = \"open\" }}\n")
            );
        }
    }

    #[test]
    fn inserting_a_chord_escapes_names() {
        let updated = insert_chord("[chords]\n", "/q", "Say \"hi\" \\ there", "open").unwrap();
        let parsed: toml::Table = updated.parse().unwrap();
        assert_eq!(
            parsed["chords"]["/q"]["name"].as_str(),
            Some("Say \"hi\" \\ there")
        );
    }

    #[test]
    fn inserting_a_chord_refuses_keys_already_in_the_file() {
        let contents = "[chords]\n\"/s\" = { name = \"Safari\", shell = \"open\" }\n";
        let error = insert_chord(contents, "/s", "Slack", "open").unwrap_err();
        assert!(error.to_string().contains("already have a chord"));
    }

    #[cfg(unix)]
    #[test]
    fn saving_keeps_symlinks_and_permissions_and_deleting_prunes_empty_folders() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = temporary_dir();
        create_package(&dir, "default").unwrap();
        let root = dir.join("default");
        let dotfiles = temporary_dir();
        fs::create_dir_all(&dotfiles).unwrap();
        let target = dotfiles.join("macos.toml");
        let starter = starter_contents("default");
        fs::write(&target, &starter).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
        fs::remove_file(root.join(STARTER_PATHSLUG)).unwrap();
        symlink(&target, root.join(STARTER_PATHSLUG)).unwrap();

        let edited = "name = 'Linked'\n[chords]\n";
        save_file(&root, STARTER_PATHSLUG, edited, Some(&starter)).unwrap();
        assert!(
            fs::symlink_metadata(root.join(STARTER_PATHSLUG))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_to_string(&target).unwrap(), edited);
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o600
        );

        let app = "chords/com/apple/finder/macos.toml";
        save_file(&root, app, edited, None).unwrap();
        // Finder leaves `.DS_Store` files in folders the user opens.
        fs::write(root.join("chords/.DS_Store"), [0, 0, 0, 1, 0xff, 0xfe]).unwrap();
        assert_eq!(chords_files(&root).unwrap(), vec![app, STARTER_PATHSLUG]);
        assert!(import_packages(&dir).1[0].error.is_none());
        delete_file(&root, app).unwrap();
        assert!(!root.join("chords/com").exists());
        assert!(root.join("chords").is_dir());
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(dotfiles).unwrap();
    }
}
