use crate::app::AppHandleExt;
use crate::app::chord_package_manager::chord_package_registry::{
    ChordPackageRegistry, ImportedPackages, core,
};
use crate::app::chord_package_manager::{
    ChordJsPackage, ChordPackage, ChordReference, app_chords_file, chords_file_app_id,
};
use crate::app::placeholder_chord_store::FilePlaceholderAssignments;
use crate::app::state::AppSingleton;
use crate::models::{
    CORE_CHORD_PACKAGE, Chord, ChordAction, ChordEventTrigger, ChordInput, ChordInputEvent,
    ChordsFileImportOverride, CompiledChordsFile, CompiledChordsFileHandler, FilePathslug,
    ParsedChordsFile, RawChordPackage, RawChordsFile, TypedKeys, is_core_chords_file,
};
use crate::state::{
    ChordPackageManagerObservable, ChordPackageManagerState, GitReposObservable,
    HintPanelChordsFile, HintPanelPackage, Observable,
};
use anyhow::{Context, Result};
use nject::{inject, injectable};
use ordermap::OrderMap;
use parking_lot::{Mutex, RwLock};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tauri::AppHandle;

#[injectable]
pub struct ChordPackageManager {
    pub registry: ChordPackageRegistry,

    /// An ordered mapping from package name to package. Uses an OrderMap to allow the user to
    /// prioritize certain packages
    /// Shared, so matching a key and publishing the state never copy a package's sources.
    #[inject(RwLock::new(OrderMap::new()))]
    packages: RwLock<OrderMap<String, Arc<ChordPackage>>>,

    /// On-disk roots of the loaded packages that have JS.
    #[inject(RwLock::new(HashMap::new()))]
    package_roots: RwLock<HashMap<String, PathBuf>>,

    #[inject(tokio::sync::Mutex::new(()))]
    reload_lock: tokio::sync::Mutex<()>,

    #[inject(AtomicU64::new(0))]
    reload_requested: AtomicU64,

    #[inject(AtomicU64::new(0))]
    reload_completed: AtomicU64,

    #[inject(Mutex::new(None))]
    last_reload_error: Mutex<Option<String>>,

    /// Whether a load has finished. Until then only the core package's bindings are in use, so
    /// packages are published before their handlers have registered (see `register_handlers`).
    #[inject(AtomicBool::new(false))]
    loaded: AtomicBool,

    #[inject(Mutex::new(HashMap::new()))]
    loaded_placeholder_settings: Mutex<HashMap<String, PackagePlaceholderSettings>>,

    /// App IDs that chords files claim for bare executables through `executables`, keyed by
    /// executable file name.
    #[inject(RwLock::new(HashMap::new()))]
    executable_app_ids: RwLock<HashMap<String, String>>,

    observable: ChordPackageManagerObservable,
    handle: AppHandle,
}

#[derive(PartialEq)]
struct PackagePlaceholderSettings {
    default_global_prefix: char,
    assigned: FilePlaceholderAssignments,
}

/// A package read and parsed, ready to compile with or without its handlers.
struct ParsedPackage {
    name: String,
    version: Option<String>,
    display_name: Option<String>,
    js_package: Option<ChordJsPackage>,
    chords_files: Vec<FilePathslug>,
    parsed_chords_files: HashMap<PathBuf, ParsedChordsFile>,
    errors: Vec<String>,
}

/// What compiling a chords file does about its JS handlers.
#[derive(Clone, Copy)]
enum Handlers {
    /// Leaves them out, for a package that is `loading`.
    Pending,
    /// Registers them with the package's worker.
    Register,
    /// Stands in for a worker, given the package and the event.
    #[cfg(test)]
    Fake(fn(&str, &str) -> FakeRegistration),
}

#[cfg(test)]
type FakeRegistration = std::pin::Pin<Box<dyn Future<Output = Result<String>> + Send>>;

/// How long no package may finish before those that have are published without the rest.
/// Doubles each time, so a slow Mac doesn't publish once per package.
const STALLED_AFTER: Duration = Duration::from_millis(500);

type LoadedPackages = OrderMap<String, Arc<ChordPackage>>;
type PackageErrors = HashMap<String, Vec<String>>;

/// Registers the handlers of the packages that `packages` holds without them, a few packages
/// at a time. `publish` gets all of them at once, for the chords that need no JS, and again when
/// a package holds the others up. The caller publishes the result.
async fn register_handlers(
    packages: &mut LoadedPackages,
    errors: &mut PackageErrors,
    parsed: Vec<ParsedPackage>,
    slots: Arc<tokio::sync::Semaphore>,
    handlers: Handlers,
    mut stalled_after: Duration,
    publish: impl Fn(&LoadedPackages, &PackageErrors),
) -> Result<()> {
    publish(packages, errors);
    let mut registering = tokio::task::JoinSet::new();
    for parsed in parsed {
        let slots = slots.clone();
        registering.spawn(async move {
            let _slot = slots.acquire_owned().await;
            ChordPackageManager::compile_package(&parsed, handlers).await
        });
    }
    let mut unpublished = false;
    loop {
        match tokio::time::timeout(stalled_after, registering.join_next()).await {
            Ok(None) => return Ok(()),
            Ok(Some(registered)) => {
                let (package, package_errors) = registered?;
                errors.insert(package.name.clone(), package_errors);
                // Takes the place of the one without handlers, which keeps the order.
                packages.insert(package.name.clone(), Arc::new(package));
                unpublished = true;
            }
            Err(_) if unpublished => {
                publish(packages, errors);
                unpublished = false;
                stalled_after *= 2;
            }
            Err(_) => {}
        }
    }
}

#[cfg(test)]
#[path = "loading_tests.rs"]
pub(crate) mod loading_tests;

struct ChordInputEventContext {
    chord_package: ChordPackage,
    event: ChordInputEvent,
}

/// A package keeps what it loaded last time, worker and all, when that came from the same
/// revision of a pinned GitHub source. Official packages load through a link named after their
/// source's path, and pinned sources are directories named after the commit, so the files behind
/// the same link can't have changed. Anything else (personal, linked or third-party) loads again.
fn can_keep_loaded_package(
    root: &Path,
    previous_root: Option<&Path>,
    source: Option<&Path>,
    pinned_sources: Option<&Path>,
    worker_running: bool,
) -> bool {
    worker_running && previous_root == Some(root) && is_pinned_source(source, pinned_sources)
}

fn is_pinned_source(source: Option<&Path>, pinned_sources: Option<&Path>) -> bool {
    source
        .zip(pinned_sources)
        .is_some_and(|(source, sources)| source.starts_with(sources))
}

#[cfg(test)]
mod keep_loaded_package_tests {
    use super::*;

    #[test]
    fn only_an_unchanged_pinned_source_with_a_live_worker_is_kept() {
        let sources = Path::new("/u/.chord/packages/.sources/github.com");
        let pinned = sources.join("keychord/chords-menu/e6bb912e");
        let link = Path::new("/u/.chord/packages/@keychord/.managed/1f2e3d/chords-menu");
        let keep = |root: &Path, previous: Option<&Path>, source: &Path, running| {
            can_keep_loaded_package(root, previous, Some(source), Some(sources), running)
        };
        assert!(keep(link, Some(link), &pinned, true));
        assert!(!keep(link, Some(link), &pinned, false), "stopped worker");
        let other = Path::new("/u/.chord/packages/@keychord/.managed/4c5b6a/chords-menu");
        assert!(
            !keep(link, Some(other), &pinned, true),
            "another revision's link"
        );
        assert!(!keep(link, None, &pinned, true), "not loaded before");
        let checkout = Path::new("/u/code/chords/@keychord/chords-menu");
        assert!(
            !keep(link, Some(link), checkout, true),
            "linked to a checkout"
        );
        let personal = Path::new("/u/.chord/packages/default");
        assert!(
            !keep(personal, Some(personal), personal, true),
            "editable package"
        );
        assert!(
            !can_keep_loaded_package(link, Some(link), None, Some(sources), true),
            "source missing"
        );
    }
}

fn resolve_handler_args(
    args: &[toml::Value],
    chords_file: &ParsedChordsFile,
    import_override: Option<&ChordsFileImportOverride>,
) -> Result<Vec<toml::Value>> {
    args.iter()
        .map(|arg| {
            if let Some(name) = arg.as_str().filter(|name| name.starts_with('$')) {
                return import_override
                    .and_then(|value| value.meta.get(name))
                    .or_else(|| chords_file.meta.get(name))
                    .cloned()
                    .with_context(|| format!("missing arg {name}"));
            }
            Ok(arg.clone())
        })
        .collect()
}

/// Takes out the actions that emit to a handler that failed to load, and the chords left with
/// none, so one handler that can't load (such as a native add-on built for another architecture)
/// doesn't take the rest of its file with it. Returns how many chords were dropped.
fn without_failed_handlers(
    chords: Vec<Chord>,
    failed_events: &HashSet<String>,
) -> (Vec<Chord>, usize) {
    if failed_events.is_empty() {
        return (chords, 0);
    }
    let before = chords.len();
    let chords = chords
        .into_iter()
        .filter_map(|mut chord| {
            let count = chord.actions.len();
            chord.actions.retain(|action| {
                !matches!(action, ChordAction::Emit(emit) if failed_events.contains(&emit.event_key))
            });
            // A chord that never had actions is the package's business, not a failed handler's.
            (chord.actions.len() == count || !chord.actions.is_empty()).then_some(chord)
        })
        .collect::<Vec<_>>();
    let dropped = before - chords.len();
    (chords, dropped)
}

#[cfg(test)]
mod handler_args_tests {
    use super::*;

    #[test]
    fn a_handler_that_fails_to_load_only_takes_the_chords_that_need_it() {
        let file: ParsedChordsFile = r#"
name = "Menu"
[on.menu]
file = "menu.js"
[on.tray]
file = "tray.js"
[chords]
'=0' = { name = "Apple menu", '@input:menu' = [] }
'=vu' = { name = "Volume Up", shortcut = "AudioVolumeUp" }
'=x' = { name = "Either", shortcut = "cmd+x", '@input:menu' = ["x"] }
'=c' = { name = "Control Center", '@input:tray' = ["CONTROL_CENTER"] }
"#
        .parse()
        .unwrap();
        let failed = HashSet::from(["menu".to_string()]);
        let (chords, dropped) = without_failed_handlers(file.chords.clone(), &failed);
        let mut names = chords
            .iter()
            .map(|chord| chord.name.as_str())
            .collect::<Vec<_>>();
        names.sort();
        assert_eq!(names, ["Control Center", "Either", "Volume Up"]);
        assert_eq!(dropped, 1);
        let either = chords.iter().find(|chord| chord.name == "Either").unwrap();
        assert!(matches!(
            either.actions.as_slice(),
            [ChordAction::Shortcut(_)]
        ));

        let (all, dropped) = without_failed_handlers(file.chords.clone(), &HashSet::new());
        assert_eq!((all.len(), dropped), (file.chords.len(), 0));
    }

    #[test]
    fn import_meta_overrides_handler_args() {
        let base: ParsedChordsFile = r#"
name = "JetBrains Base Chords"
[meta]
'$execPath' = "default-executable"
[on.command]
file = "jetbrains.js"
args = ['$execPath', "literal", 42, true]
"#
        .parse()
        .unwrap();
        let rustrover: ParsedChordsFile = r#"
name = "RustRover"
[[import]]
file = "base.toml"
[import.override.meta]
'$execPath' = "/Applications/RustRover.app/Contents/MacOS/rustrover"
"#
        .parse()
        .unwrap();
        let args = &base.handlers["command"].args;
        let resolved =
            resolve_handler_args(args, &base, rustrover.imports[0].r#override.as_ref()).unwrap();
        assert_eq!(
            resolved[0].as_str(),
            Some("/Applications/RustRover.app/Contents/MacOS/rustrover")
        );
        assert_eq!(&resolved[1..], &args[1..]);
        assert_eq!(
            resolve_handler_args(args, &base, None).unwrap()[0].as_str(),
            Some("default-executable")
        );
        let missing = vec![toml::Value::String("$missing".into())];
        assert_eq!(
            resolve_handler_args(&missing, &base, None)
                .unwrap_err()
                .to_string(),
            "missing arg $missing"
        );
    }
}

fn executable_key(executable: &str) -> std::borrow::Cow<'_, str> {
    if cfg!(windows) {
        executable.to_ascii_lowercase().into()
    } else {
        executable.into()
    }
}

/// Claims follow package priority; a later package cannot take over an executable.
fn executable_app_ids<'a>(
    packages: impl IntoIterator<Item = &'a Arc<ChordPackage>>,
) -> HashMap<String, String> {
    let mut app_ids = HashMap::<String, String>::new();
    for package in packages {
        let mut files: Vec<_> = package.compiled_chords_files.values().collect();
        files.sort_by(|a, b| a.pathslug.cmp(&b.pathslug));
        for file in files {
            if file.executables.is_empty() {
                continue;
            }
            let Some(app_id) = chords_file_app_id(&file.pathslug) else {
                log::warn!(
                    "ignoring executables in {} from {}: only app chords files can claim executables",
                    file.pathslug.display(),
                    package.name
                );
                continue;
            };
            for executable in &file.executables {
                let executable = executable_key(executable);
                match app_ids.get(executable.as_ref()) {
                    Some(existing) if existing != &app_id => log::warn!(
                        "executable {executable:?} is claimed by {existing} and {app_id} ({}); using {existing}",
                        package.name
                    ),
                    Some(_) => {}
                    None => {
                        app_ids.insert(executable.into_owned(), app_id.clone());
                    }
                }
            }
        }
    }
    app_ids
}

fn handler_ids(packages: &OrderMap<String, Arc<ChordPackage>>) -> HashSet<String> {
    packages
        .values()
        .flat_map(|package| package.compiled_chords_files.values())
        .flat_map(|file| file.handlers.iter())
        .map(|handler| handler.handler_id.clone())
        .collect()
}

/// Every package's hints and global chords, and the chords of the files the Hint Panel's
/// page shows for this app: the frontmost app's, and the Finder's while a file picker is
/// open. The page reads a file's app from its folder, as `chords_folder_app_id` does.
fn hint_panel_packages(
    packages: &OrderMap<String, Arc<ChordPackage>>,
    app_id: Option<&str>,
    file_picker_active: bool,
) -> Vec<HintPanelPackage> {
    let shown = |pathslug: &Path| {
        chords_folder_app_id(pathslug).is_some_and(|folder_app| {
            Some(folder_app.as_str()) == app_id
                || (file_picker_active && folder_app == "com.apple.finder")
        })
    };
    packages
        .values()
        .map(|package| HintPanelPackage {
            name: package.name.clone(),
            chords_files: package
                .compiled_chords_files
                .iter()
                .map(|(pathslug, file)| {
                    let chords = if shown(pathslug) {
                        file.chords.clone()
                    } else {
                        Vec::new()
                    };
                    let file = HintPanelChordsFile {
                        chords,
                        chord_hints: file.chord_hints.clone(),
                    };
                    (pathslug.clone(), file)
                })
                .collect(),
            global_chords: package.global_chords.clone(),
        })
        .collect()
}

/// The app of a chords file's folder, whatever the file is called, as the Hint Panel's
/// page reads it and handlers get it: `chords/com/apple/Safari/macos.toml` is
/// `com.apple.Safari`, and a root file is the empty string.
fn chords_folder_app_id(pathslug: &Path) -> Option<String> {
    let folder = pathslug.parent()?.strip_prefix("chords").ok()?;
    let parts = folder
        .iter()
        .map(|part| part.to_str())
        .collect::<Option<Vec<_>>>()?;
    Some(parts.join("."))
}

/// The handlers that chords can run in these apps: those of the apps' own chords files,
/// found as `ChordPackage::chords_in_file` finds them, and of every file
/// with global chords. A file's handlers include those of the files it imports.
fn handler_ids_for_apps(
    packages: &OrderMap<String, Arc<ChordPackage>>,
    app_ids: &[String],
) -> HashSet<String> {
    let app_files: HashSet<PathBuf> = app_ids
        .iter()
        .map(|app_id| app_chords_file(app_id))
        .collect();
    let mut handler_ids = HashSet::new();
    for package in packages.values() {
        let global_files: HashSet<&PathBuf> = package
            .global_chords
            .iter()
            .map(|reference| &reference.chords_file_pathslug)
            .collect();
        for (pathslug, file) in &package.compiled_chords_files {
            if app_files.contains(pathslug) || global_files.contains(pathslug) {
                handler_ids.extend(
                    file.handlers
                        .iter()
                        .map(|handler| handler.handler_id.clone()),
                );
            }
        }
    }
    handler_ids
}

/// `assigned` holds the user's placeholder values for this file, by placeholder name.
fn parse_package_chords_file(
    path: &Path,
    contents: &str,
    assigned: &HashMap<String, String>,
    default_global_prefix: char,
) -> Result<ParsedChordsFile> {
    ParsedChordsFile::parse_with_placeholders(contents, assigned, default_global_prefix)
        .with_context(|| format!("Failed to parse {}", path.display()))
}

/// Whether a file belongs to a package vendored under `chords/@scope/`. Its chords only run
/// through the files that import it, which compile it as part of themselves.
fn is_bundled_chords_file(pathslug: &Path) -> bool {
    pathslug
        .components()
        .nth(1)
        .and_then(|part| part.as_os_str().to_str())
        .is_some_and(|part| part.starts_with('@'))
}

fn imported_chords_path(pathslug: &Path, file: &Path) -> PathBuf {
    if is_bundled_chords_file(pathslug) {
        pathslug
            .components()
            .take(3)
            .collect::<PathBuf>()
            .join("chords")
            .join(file)
    } else {
        Path::new("chords").join(file)
    }
}

/// Validate without Rust recursion: a package import cycle otherwise overflows the GUI stack.
fn validate_chords_imports(root: &Path, files: &HashMap<PathBuf, ParsedChordsFile>) -> Result<()> {
    let mut pending = vec![(root.to_path_buf(), false)];
    let mut visiting = HashSet::new();
    let mut visits = 0;
    let mut items = 0;
    while let Some((path, exit)) = pending.pop() {
        if exit {
            visiting.remove(&path);
            continue;
        }
        anyhow::ensure!(
            visiting.insert(path.clone()),
            "cyclic chords import at {}",
            path.display()
        );
        anyhow::ensure!(
            visiting.len() <= 64,
            "chords imports exceed 64 levels at {}",
            path.display()
        );
        visits += 1;
        let file = files
            .get(&path)
            .with_context(|| format!("import file {} not found", path.display()))?;
        items += file.chords.len() + file.handlers.len() + file.chord_hints.len();
        anyhow::ensure!(
            visits + pending.len() + file.imports.len() <= 4096 && items <= 100_000,
            "chords import expansion is too large at {}",
            root.display()
        );
        pending.push((path.clone(), true));
        for import in file.imports.iter().rev() {
            pending.push((imported_chords_path(&path, Path::new(&import.file)), false));
        }
    }
    Ok(())
}

#[cfg(test)]
mod package_selection_tests {
    use super::*;

    #[test]
    fn duplicate_chord_keys_report_the_file() {
        let path = Path::new("chords/com/apple/systempreferences/macos.toml");
        let contents = r#"
name = "System Preferences"
[chords]
'/,' = { name = "System Preferences", shell = "open -b com.apple.systempreferences" }
'gwa' = { name = "Goto: Wallpaper" }
'gwa' = { name = "Goto: Wallet & Apple Pay" }
"#;
        let error = parse_package_chords_file(path, contents, &HashMap::new(), ';').unwrap_err();
        let details = format!("{error:#}");
        assert!(details.contains(&path.display().to_string()));
        assert!(details.contains("duplicate key"));
        assert!(details.contains("'gwa'"));
    }

    #[test]
    fn invalid_chord_definitions_are_reported_after_toml_parsing() {
        let path = Path::new("chords/macos.toml");
        let contents = r#"
name = "Invalid handler"
[on.input]
file = 42
"#;
        // The raw representation accepts this TOML, but normalization rejects the handler.
        toml::from_str::<RawChordsFile>(contents).unwrap();
        let error = format!(
            "{:#}",
            parse_package_chords_file(path, contents, &HashMap::new(), ';').unwrap_err()
        );
        assert!(error.contains("chords/macos.toml"));
        assert!(error.contains("handler must have the file key"));
    }

    #[test]
    fn valid_chords_can_be_loaded() {
        let parsed = parse_package_chords_file(
            Path::new("chords/macos.toml"),
            "name = 'Valid'\n[chords]\n'/,' = { shell = 'open -b com.apple.systempreferences' }",
            &HashMap::new(),
            ';',
        )
        .unwrap();
        assert_eq!(parsed.chords.len(), 1);
        assert_eq!(parsed.chords[0].raw_trigger, "/,");
    }

    #[test]
    fn cycles_and_exponential_imports_are_rejected_before_compilation() {
        let parse = |source: &str| source.parse::<ParsedChordsFile>().unwrap();
        let a = PathBuf::from("chords/a.toml");
        let b = PathBuf::from("chords/b.toml");
        let cyclic = HashMap::from([
            (a.clone(), parse("name = 'a'\n[[import]]\nfile = 'b.toml'")),
            (b.clone(), parse("name = 'b'\n[[import]]\nfile = 'a.toml'")),
        ]);
        assert!(
            validate_chords_imports(&a, &cyclic)
                .unwrap_err()
                .to_string()
                .contains("cyclic chords import")
        );
        let mut expanding = HashMap::new();
        for index in 0..15 {
            let source = if index == 14 {
                "name = 'leaf'".into()
            } else {
                format!(
                    "name = 'branch'\n[[import]]\nfile = '{}.toml'\n[[import]]\nfile = '{}.toml'",
                    index + 1,
                    index + 1
                )
            };
            expanding.insert(
                PathBuf::from(format!("chords/{index}.toml")),
                parse(&source),
            );
        }
        assert!(
            validate_chords_imports(Path::new("chords/0.toml"), &expanding)
                .unwrap_err()
                .to_string()
                .contains("expansion is too large")
        );
    }

    #[test]
    fn valid_diamond_and_vendored_imports_keep_their_paths() {
        let parse = |source: &str| source.parse::<ParsedChordsFile>().unwrap();
        let files = HashMap::from([
            (
                PathBuf::from("chords/root.toml"),
                parse("name = 'root'\n[[import]]\nfile = 'a.toml'\n[[import]]\nfile = 'b.toml'"),
            ),
            (
                PathBuf::from("chords/a.toml"),
                parse("name = 'a'\n[[import]]\nfile = 'leaf.toml'"),
            ),
            (
                PathBuf::from("chords/b.toml"),
                parse("name = 'b'\n[[import]]\nfile = 'leaf.toml'"),
            ),
            (PathBuf::from("chords/leaf.toml"), parse("name = 'leaf'")),
        ]);
        validate_chords_imports(Path::new("chords/root.toml"), &files).unwrap();
        assert_eq!(
            imported_chords_path(
                Path::new("chords/@scope/package/chords/root.toml"),
                Path::new("leaf.toml")
            ),
            PathBuf::from("chords/@scope/package/chords/leaf.toml")
        );
    }
}

impl ChordPackageManager {
    pub(super) fn init_core_package(&self) -> Result<()> {
        let package = super::chord_package_registry::core::load_core_package(
            &self.registry.local.package_store()?,
        )?;
        let (hints, halt_template) =
            super::chord_package_registry::core::meta_configuration(&package)?;
        let package = Arc::new(package);
        *self.packages.write() = OrderMap::from([(package.name.clone(), package.clone())]);
        self.update_executable_app_ids();
        self.observable.set_state(|_| ChordPackageManagerState {
            packages: vec![package],
            ..Default::default()
        })?;
        self.handle
            .app_state()
            .chord_mode_manager()
            .configure_meta_commands(hints, halt_template)
    }

    /// Installs every package's newest release and reloads the chords if any moved.
    pub async fn update_packages(&self) -> Result<()> {
        let moved = self.registry.git.git_repos_store.check_updates().await?;
        if !moved.is_empty() {
            self.reload_all().await?;
        }
        Ok(())
    }

    pub async fn reload_all(&self) -> Result<()> {
        let request = self.reload_requested.fetch_add(1, Ordering::SeqCst) + 1;
        let _reload_guard = self.reload_lock.lock().await;

        if self.reload_completed.load(Ordering::SeqCst) >= request {
            return self.last_reload_result();
        }

        // Include every request that arrived while this caller was waiting. Requests arriving
        // during the reload will be handled by one trailing caller instead of creating a queue of
        // complete reloads.
        let generation = self.reload_requested.load(Ordering::SeqCst);
        let result = self.reload_once().await;
        *self.last_reload_error.lock() = result.as_ref().err().map(|error| format!("{error:#}"));
        self.reload_completed.store(generation, Ordering::SeqCst);
        result
    }

    /// Changes every package before a single reload, so bulk approval does not reload once per
    /// package.
    pub async fn set_package_approvals(&self, identities: &[String], approved: bool) -> Result<()> {
        let _reload_guard = self.reload_lock.lock().await;
        let available = self.observable.get_state()?.third_party_packages;
        let packages = identities
            .iter()
            .map(|identity| {
                available
                    .iter()
                    .find(|package| &package.identity == identity)
                    .context("Package is no longer available. Reload Chord and review it again.")
            })
            .collect::<Result<Vec<_>>>()?;
        let targets = packages
            .iter()
            .map(|package| (Path::new(&package.path), package.identity.as_str()))
            .collect::<Vec<_>>();
        self.registry.trust.set_approvals(&targets, approved)?;
        if !approved {
            // Revoke before reading any sources: even a failed reload must not leave the
            // package's old shortcuts, lifecycle callbacks, or supervised workers active.
            if let Err(error) = self.handle.app_state().chord_mode_manager().stop_loops() {
                // Cancellation happens before publishing the loop state; keep revoking even
                // if the UI could not be notified.
                log::warn!("Failed to publish stopped loops while revoking approval: {error:#}");
            }
            for package in &packages {
                {
                    let mut loaded = self.packages.write();
                    if package.name == CORE_CHORD_PACKAGE {
                        if let Some(loaded_core) = loaded.get_mut(&package.name) {
                            let loaded_core = Arc::make_mut(loaded_core);
                            // Keep the already compiled protected bindings if the source disappeared.
                            loaded_core.version = core::bundled_version();
                            loaded_core.display_name = core::bundled_display_name();
                            loaded_core.js_package = None;
                            loaded_core
                                .compiled_chords_files
                                .retain(|path, _| is_core_chords_file(&package.name, path));
                            loaded_core
                                .chords_files
                                .retain(|path| is_core_chords_file(&package.name, path));
                            loaded_core.global_chords.retain(|chord| {
                                is_core_chords_file(&package.name, &chord.chords_file_pathslug)
                            });
                        }
                    } else {
                        loaded.remove(&package.name);
                    }
                }
                self.package_roots.write().remove(&package.name);
            }
            let retained = handler_ids(&self.packages.read());
            let roots = self.package_roots.read().clone();
            crate::bun_js::package_worker::retain_handlers(retained, roots);
            self.update_executable_app_ids();
            self.observable.set_state(|mut state| {
                state.packages = self.packages.read().values().cloned().collect();
                for entry in &mut state.third_party_packages {
                    if identities.contains(&entry.identity) {
                        entry.approved = false;
                    }
                }
                state
            })?;
        }
        self.reload_once().await
    }

    fn last_reload_result(&self) -> Result<()> {
        match self.last_reload_error.lock().clone() {
            Some(error) => Err(anyhow::anyhow!(error)),
            None => Ok(()),
        }
    }

    /// Loads every package next to the ones in use, then swaps them in together. If it fails,
    /// the ones in use stay.
    async fn reload_once(&self) -> Result<()> {
        let result = self.load_and_publish().await;
        if result.is_err() {
            crate::bun_js::package_worker::discard_loading();
            if !self.loaded.load(Ordering::SeqCst) {
                // The first load may have published packages whose workers are gone now.
                if let Err(error) = self
                    .handle
                    .app_state()
                    .chord_mode_manager()
                    .stop_loops()
                    .and_then(|()| self.init_core_package())
                {
                    log::error!("Failed to go back to the core package: {error:#}");
                }
            }
        }
        result
    }

    async fn load_and_publish(&self) -> Result<()> {
        let ImportedPackages {
            packages: raw_chord_packages,
            personal: personal_packages,
            third_party: third_party_packages,
            repos: package_repos,
        } = self.registry.import_all_packages()?;
        let previous_roots = self.package_roots.read().clone();

        let next_roots = raw_chord_packages
            .values()
            .filter(|package| !package.js_files_contents.is_empty())
            .map(|package| (package.package_name(), package.root.clone()))
            .collect::<HashMap<_, _>>();

        // Packages earlier in the order win within each scope (see `rank_packages`).
        let personal_names = personal_packages
            .iter()
            .filter_map(|state| state.name.clone())
            .collect::<Vec<_>>();
        let saved_order = self.saved_package_order();
        let (ranked, order) = rank_packages(
            raw_chord_packages.keys().cloned(),
            &personal_names,
            &saved_order,
            &builtin_packages(),
        );
        if order != saved_order {
            // Remember where newly seen packages went, so a later install lands above them.
            if let Err(error) = self
                .handle
                .app_state()
                .chord_package_store()
                .set_order(order)
            {
                log::warn!("Failed to save the package order: {error:#}");
            }
        }
        let mut raw_chord_packages = raw_chord_packages;
        let raw_chord_packages = ranked
            .iter()
            .filter_map(|name| raw_chord_packages.remove_entry(name))
            .collect::<Vec<_>>();

        let first_load = !self.loaded.load(Ordering::SeqCst);
        let mut unregistered = Vec::new();
        let mut chord_packages = OrderMap::new();
        let mut package_errors = HashMap::new();
        let mut next_placeholder_settings = HashMap::new();
        let app_state = self.handle.app_state();
        let default_global_prefix = app_state
            .settings()
            .default_global_prefix_for_placeholders()?;
        let mut assignments = app_state
            .placeholder_chord_store()
            .assigned_by_package()
            .unwrap_or_else(|error| {
                log::warn!("couldn't read placeholder values: {error:#}");
                HashMap::new()
            });
        let previous_packages = self.packages.read().clone();
        let previous_errors = self
            .observable
            .get_state()
            .map(|state| state.errors)
            .unwrap_or_default();
        let pinned_sources = self
            .registry
            .git
            .git_repos_store
            .github_repos_dir()
            .ok()
            .and_then(|sources| std::fs::canonicalize(sources).ok());
        // A package with JavaScript starts a process of its own, so a few load at a time.
        let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get());
        let slots = Arc::new(tokio::sync::Semaphore::new((cores / 2).clamp(1, 4)));
        let mut loading = tokio::task::JoinSet::new();
        for (package_name, raw_chord_package) in raw_chord_packages {
            let placeholder_settings = PackagePlaceholderSettings {
                default_global_prefix,
                assigned: assignments.remove(&package_name).unwrap_or_default(),
            };
            let source = std::fs::canonicalize(&raw_chord_package.root).ok();
            // Adding one pack used to restart every package's worker, which takes a while for
            // each under Rosetta.
            let kept = previous_packages.get(&package_name).filter(|_| {
                !raw_chord_package.js_files_contents.is_empty()
                    && self.loaded_placeholder_settings.lock().get(&package_name)
                        == Some(&placeholder_settings)
                    && can_keep_loaded_package(
                        &raw_chord_package.root,
                        previous_roots.get(&package_name).map(PathBuf::as_path),
                        source.as_deref(),
                        pinned_sources.as_deref(),
                        crate::bun_js::package_worker::is_running(&package_name),
                    )
            });
            if let Some(package) = kept {
                log::debug!("keeping package {package_name}: same pinned revision, worker running");
                let errors = previous_errors
                    .get(&package_name)
                    .cloned()
                    .unwrap_or_default();
                next_placeholder_settings.insert(package_name.clone(), placeholder_settings);
                package_errors.insert(package_name, errors);
                chord_packages.insert(package.name.clone(), package.clone());
                continue;
            }
            let pinned = is_pinned_source(source.as_deref(), pinned_sources.as_deref());
            let handle = self.handle.clone();
            let slots = slots.clone();
            loading.spawn(async move {
                let _slot = slots.acquire_owned().await;
                let handlers = if first_load {
                    Handlers::Pending
                } else {
                    Handlers::Register
                };
                let loaded = handle
                    .app_state()
                    .chord_package_manager()
                    .load_package(raw_chord_package, &placeholder_settings, handlers, pinned)
                    .await;
                (package_name, placeholder_settings, loaded)
            });
        }
        while let Some(loaded) = loading.join_next().await {
            let (package_name, placeholder_settings, loaded) = loaded?;
            match loaded {
                Ok((package, errors, parsed)) => {
                    if package.loading {
                        unregistered.push(parsed);
                    }
                    next_placeholder_settings.insert(package_name.clone(), placeholder_settings);
                    package_errors.insert(package_name, errors);
                    chord_packages.insert(package.name.clone(), Arc::new(package));
                }
                Err(error) => {
                    log::error!(
                        "skipping package {package_name} because of loading error: {error:?}"
                    );
                    package_errors.insert(package_name, vec![format!("{error:#}")]);
                }
            }
        }
        // They finish in any order; the ranking decides which of them wins.
        let mut loaded = std::mem::take(&mut chord_packages);
        chord_packages.extend(ranked.iter().filter_map(|name| loaded.remove_entry(name)));

        if !unregistered.is_empty() {
            let publish = |packages: &LoadedPackages, errors: &PackageErrors| {
                if !packages.contains_key(CORE_CHORD_PACKAGE) {
                    return;
                }
                *self.packages.write() = packages.clone();
                self.update_executable_app_ids();
                let mut errors = errors.clone();
                errors.retain(|_, errors| !errors.is_empty());
                let published = self.observable.set_state(|_| ChordPackageManagerState {
                    packages: packages.values().cloned().collect(),
                    errors,
                    personal_packages: personal_packages.clone(),
                    third_party_packages: third_party_packages.clone(),
                    package_repos: package_repos.clone(),
                    builtin_packages: builtin_packages().into_iter().collect(),
                });
                if let Err(error) = published {
                    log::warn!("Failed to show the packages that are loading: {error:#}");
                }
            };
            register_handlers(
                &mut chord_packages,
                &mut package_errors,
                unregistered,
                slots,
                Handlers::Register,
                STALLED_AFTER,
                publish,
            )
            .await?;
        }

        let core = chord_packages
            .get(CORE_CHORD_PACKAGE)
            .context("Chord's core package must remain loaded")?;
        let (hints, halt_template) = super::chord_package_registry::core::meta_configuration(core)?;

        let next_handler_ids = handler_ids(&chord_packages);
        let observable_packages = chord_packages.values().cloned().collect();

        // Loops hold on to the handlers of the packages they started with. Those started during
        // the first load use the workers that stay.
        if !first_load {
            self.handle.app_state().chord_mode_manager().stop_loops()?;
        }
        *self.packages.write() = chord_packages;
        self.loaded.store(true, Ordering::SeqCst);
        *self.package_roots.write() = next_roots;
        *self.loaded_placeholder_settings.lock() = next_placeholder_settings;
        self.update_executable_app_ids();
        self.handle
            .app_state()
            .chord_mode_manager()
            .configure_meta_commands(hints, halt_template)?;
        package_errors.retain(|_, errors| !errors.is_empty());
        let observable_result = self.observable.set_state(|_| ChordPackageManagerState {
            packages: observable_packages,
            errors: package_errors,
            personal_packages,
            third_party_packages,
            package_repos,
            builtin_packages: builtin_packages().into_iter().collect(),
        });

        let roots = self.package_roots.read().clone();
        crate::bun_js::package_worker::retain_handlers(next_handler_ids, roots);

        observable_result?;
        Ok(())
    }

    pub fn get_package_by_name(&self, package_name: &str) -> Option<Arc<ChordPackage>> {
        self.packages.read().get(package_name).cloned()
    }

    fn saved_package_order(&self) -> Vec<String> {
        self.handle
            .app_state()
            .chord_package_store()
            .order()
            .inspect_err(|error| log::warn!("Failed to read the package order: {error:#}"))
            .unwrap_or_default()
    }

    /// Saves the library's order and applies it without a reload, so running loops and package
    /// workers carry on. Personal packages keep their folder order.
    pub async fn set_package_order(&self, order: Vec<String>) -> Result<()> {
        let _reload_guard = self.reload_lock.lock().await;
        let store = self.handle.app_state().chord_package_store();
        store.set_order(merge_package_order(&store.order()?, order))?;
        let state = self.observable.get_state()?;
        let personal_names = state
            .personal_packages
            .iter()
            .filter_map(|state| state.name.clone())
            .collect::<Vec<_>>();
        let saved_order = self.saved_package_order();
        let packages = {
            let mut packages = self.packages.write();
            let (ranked, _) = rank_packages(
                packages.keys().cloned(),
                &personal_names,
                &saved_order,
                &builtin_packages(),
            );
            let mut reordered = OrderMap::new();
            for name in ranked {
                if let Some(package) = packages.get(&name) {
                    reordered.insert(name, package.clone());
                }
            }
            *packages = reordered;
            packages.values().cloned().collect::<Vec<_>>()
        };
        // Executable claims follow package priority.
        self.update_executable_app_ids();
        self.observable.set_state(|mut state| {
            state.packages = packages;
            state
        })?;
        Ok(())
    }

    /// The app ID a loaded chords file claims for a bare executable with this file name.
    pub fn app_id_for_executable(&self, executable_name: &str) -> Option<String> {
        self.executable_app_ids
            .read()
            .get(executable_key(executable_name).as_ref())
            .cloned()
    }

    /// Rebuilds the executable claims, then re-resolves the frontmost app, which may be a bare
    /// executable that a changed package now claims.
    fn update_executable_app_ids(&self) {
        let app_ids = executable_app_ids(self.packages.read().values());
        *self.executable_app_ids.write() = app_ids;
        if let Err(error) = self.handle.app_state().frontmost().refresh() {
            log::error!("failed to re-resolve the frontmost app: {error:#}");
        }
    }

    /// On-disk root of a package whose JS has been loaded (see `package_roots`).
    pub fn package_root(&self, package_name: &str) -> Option<PathBuf> {
        self.package_roots.read().get(package_name).cloned()
    }

    /// What the Hint Panel draws from while this app is frontmost (see `HintPanelState`).
    pub fn hint_panel_packages(
        &self,
        app_id: Option<&str>,
        file_picker_active: bool,
    ) -> Vec<HintPanelPackage> {
        hint_panel_packages(&self.packages.read(), app_id, file_picker_active)
    }

    /// Starts the package workers that chords in the frontmost app can run in: those of
    /// its own chords files (the Finder's too while a file picker is open) and of every
    /// file with global chords. Workers exit while unused, so Chord Mode starts these
    /// while the chord is typed; any other handler starts its worker when it runs.
    pub fn start_workers_for_frontmost_app(&self) {
        let frontmost = self.handle.app_state().frontmost();
        let mut app_ids: Vec<String> = frontmost
            .chord_application()
            .ok()
            .flatten()
            .into_iter()
            .collect();
        if frontmost.chord_file_picker_active() {
            app_ids.push("com.apple.finder".to_string());
        }
        let handler_ids = handler_ids_for_apps(&self.packages.read(), &app_ids);
        crate::bun_js::package_worker::warm(handler_ids);
    }

    async fn load_package(
        &self,
        mut raw_chord_package: RawChordPackage,
        placeholder_settings: &PackagePlaceholderSettings,
        handlers: Handlers,
        pinned: bool,
    ) -> Result<(ChordPackage, Vec<String>, ParsedPackage)> {
        let name = raw_chord_package.package_name();
        log::debug!("loading package {}", name);
        let root = raw_chord_package.root.clone();
        anyhow::ensure!(
            self.registry.local.package_store()?.contains(&root),
            "Package {name} must load from ~/.chord/packages"
        );
        let js_files = std::mem::take(&mut raw_chord_package.js_files_contents);
        let js_package = self.load_js_package(&name, root, js_files, pinned).await?;
        let parsed = Self::parse_package(raw_chord_package, js_package, placeholder_settings);
        let (package, errors) = Self::compile_package(&parsed, handlers).await;
        Ok((package, errors, parsed))
    }

    fn parse_package(
        raw_chord_package: RawChordPackage,
        js_package: Option<ChordJsPackage>,
        placeholder_settings: &PackagePlaceholderSettings,
    ) -> ParsedPackage {
        let name = raw_chord_package.package_name();
        let mut version = raw_chord_package.package_version();
        if version.is_none() && name == CORE_CHORD_PACKAGE {
            version = core::bundled_version();
        }
        let display_name = raw_chord_package.package_display_name();

        let mut chords_files = Vec::new();
        let mut parsed_chords_files = HashMap::new();
        let mut errors = Vec::new();
        let no_assigned_placeholders = HashMap::new();

        for (path, contents) in raw_chord_package.chords_files_contents {
            if !is_core_chords_file(&name, &path)
                && crate::models::is_other_platform_chords_file(&path)
            {
                continue;
            }
            if let Err(error) = toml::from_str::<RawChordsFile>(&contents)
                .with_context(|| format!("Failed to parse {}", path.display()))
            {
                log::error!("error when loading package {name}: {error:#}");
                errors.push(format!("{error:#}"));
                continue;
            }
            chords_files.push(path.clone());
            let parsed = if is_core_chords_file(&name, &path) {
                ParsedChordsFile::parse_core(&contents).with_context(|| {
                    format!("Failed to parse protected core file {}", path.display())
                })
            } else {
                let assigned = placeholder_settings
                    .assigned
                    .get(path.to_string_lossy().as_ref())
                    .unwrap_or(&no_assigned_placeholders);
                parse_package_chords_file(
                    &path,
                    &contents,
                    assigned,
                    placeholder_settings.default_global_prefix,
                )
            };
            match parsed {
                Ok(parsed) => {
                    parsed_chords_files.insert(path, parsed);
                }
                Err(error) => {
                    log::error!("error when loading package {name}: {error:#}");
                    errors.push(format!("{error:#}"));
                }
            }
        }

        chords_files.sort();

        ParsedPackage {
            name,
            version,
            display_name,
            js_package,
            chords_files,
            parsed_chords_files,
            errors,
        }
    }

    async fn compile_package(
        parsed: &ParsedPackage,
        handlers: Handlers,
    ) -> (ChordPackage, Vec<String>) {
        let ParsedPackage {
            name,
            js_package,
            parsed_chords_files,
            ..
        } = parsed;
        let mut errors = parsed.errors.clone();
        let mut compiled_chords_files = HashMap::new();
        let mut global_chords = Vec::new();

        // Compile sequentially inside this package's bounded worker queue.
        for (pathslug, parsed_chord_file) in parsed_chords_files {
            if is_bundled_chords_file(pathslug) {
                continue;
            }
            if !cfg!(target_os = "macos")
                && !crate::models::is_platform_chords_file(pathslug)
                && !is_core_chords_file(name, pathslug)
            {
                continue;
            }
            let mut handler_errors = Vec::new();
            let compile_result = Self::compile_chords_file(
                parsed_chord_file,
                pathslug.clone(),
                js_package,
                parsed_chords_files,
                &None,
                handlers,
                &mut handler_errors,
            )
            .await;
            errors.extend(handler_errors);

            match compile_result {
                Ok(chords_file) => {
                    log::debug!(
                        "compiled chords file {:#?} with {} chords",
                        Path::new(name).join(pathslug),
                        chords_file.chords.len()
                    );

                    for chord in &chords_file.chords {
                        if crate::models::is_global_trigger(&chord.raw_trigger)
                            || is_core_chords_file(name, pathslug)
                        {
                            global_chords.push(ChordReference {
                                package_name: name.clone(),
                                chords_file_pathslug: pathslug.clone(),
                                chord: chord.clone(),
                            });
                        }
                    }

                    compiled_chords_files.insert(pathslug.clone(), chords_file);
                }
                Err(e) => {
                    log::error!(
                        "skipping chords file {:?} in {} because of compilation error: {:#}",
                        pathslug,
                        name,
                        e
                    );
                    errors.push(format!("Failed to compile {}: {e:#}", pathslug.display()));
                }
            }
        }

        let chord_package = ChordPackage {
            name: name.clone(),
            version: parsed.version.clone(),
            display_name: parsed.display_name.clone(),
            js_package: js_package.clone(),
            compiled_chords_files,
            chords_files: parsed.chords_files.clone(),
            global_chords,
            loading: matches!(handlers, Handlers::Pending)
                && parsed_chords_files
                    .values()
                    .any(|file| !file.handlers.is_empty()),
        };

        (chord_package, errors)
    }

    async fn load_js_package(
        &self,
        package_name: &str,
        root: PathBuf,
        files: HashMap<FilePathslug, String>,
        pinned: bool,
    ) -> Result<Option<ChordJsPackage>> {
        log::debug!("loading JS package {}", package_name);

        if files.is_empty() {
            log::debug!("JS package {} was empty", package_name);
            return Ok(None);
        }

        let package = ChordJsPackage::builder(self.handle.clone(), package_name, root)
            .load(files, pinned)
            .await?;
        Ok(Some(package))
    }

    async fn compile_chords_file(
        chords_file: &ParsedChordsFile,
        pathslug: FilePathslug,
        js_package: &Option<ChordJsPackage>,
        parsed_chords_files: &HashMap<PathBuf, ParsedChordsFile>,
        r#override: &Option<ChordsFileImportOverride>,
        handlers_mode: Handlers,
        handler_errors: &mut Vec<String>,
    ) -> Result<CompiledChordsFile> {
        validate_chords_imports(&pathslug, parsed_chords_files)?;
        Self::compile_validated_chords_file(
            chords_file,
            pathslug,
            js_package,
            parsed_chords_files,
            r#override,
            handlers_mode,
            handler_errors,
        )
        .await
    }

    async fn compile_validated_chords_file(
        chords_file: &ParsedChordsFile,
        pathslug: FilePathslug,
        js_package: &Option<ChordJsPackage>,
        parsed_chords_files: &HashMap<PathBuf, ParsedChordsFile>,
        r#override: &Option<ChordsFileImportOverride>,
        handlers_mode: Handlers,
        handler_errors: &mut Vec<String>,
    ) -> Result<CompiledChordsFile> {
        log::debug!("compiling chords file {}", chords_file.name);

        let mut chords = chords_file.chords.clone();
        let mut chord_hints = chords_file.chord_hints.clone();
        let mut handlers = Vec::new();
        let mut failed_events = HashSet::new();
        for (event, handler) in &chords_file.handlers {
            let build_args = resolve_handler_args(&handler.args, chords_file, r#override.as_ref())?;

            let file = handler.file.clone();
            let raw = chords_file.raw.clone();
            let pathslug_string = pathslug
                .to_str()
                .context("failed to get pathslug as str")?
                .to_string();
            let Some(js_package) = js_package else {
                anyhow::bail!(
                    "handler {event}: a JS package (js/ directory) must be present when defining a JS handler"
                )
            };

            // Bun imports the module from disk, so `import.meta` and native module resolution
            // see the package directory.
            let Some(module_path) = js_package.resolve_file_path(&pathslug, &file)? else {
                anyhow::bail!("file {} not found in js package {}", file, js_package.name);
            };
            let registered = match handlers_mode {
                Handlers::Pending => continue,
                Handlers::Register => {
                    crate::bun_js::package_worker::register(
                        &js_package.name,
                        crate::bun_js::protocol::Request::Register {
                            module: module_path.to_string_lossy().into_owned(),
                            raw,
                            pathslug: pathslug_string,
                            app_id: chords_folder_app_id(&pathslug),
                            args: build_args,
                        },
                    )
                    .await
                }
                #[cfg(test)]
                Handlers::Fake(register) => register(&js_package.name, event).await,
            };
            match registered {
                Ok(handler_id) => handlers.push(CompiledChordsFileHandler {
                    event: event.clone(),
                    handler_id,
                }),
                // The file's other chords still work, so keep them and say what's missing.
                Err(error) => {
                    log::error!(
                        "skipping handler {event} in {} because it failed to load: {error:#}",
                        pathslug.display()
                    );
                    handler_errors.push(format!(
                        "Handler {event} in {} failed to load: {error:#}",
                        pathslug.display()
                    ));
                    failed_events.insert(event.clone());
                }
            }
        }

        for import in &chords_file.imports {
            let imported_file_path = imported_chords_path(&pathslug, Path::new(&import.file));

            let imported_file = parsed_chords_files
                .get(&imported_file_path)
                .context(format!("import file {:?} not found", imported_file_path))?;
            log::debug!(
                "resolved import file {:?} from path {:?}",
                imported_file.name,
                imported_file_path
            );

            let compiled_file = Box::pin(Self::compile_validated_chords_file(
                imported_file,
                imported_file_path,
                js_package,
                parsed_chords_files,
                &import.r#override,
                handlers_mode,
                handler_errors,
            ))
            .await?;
            chords.extend(compiled_file.chords.clone());
            chord_hints.extend(compiled_file.chord_hints.clone());
            handlers.extend(compiled_file.handlers.clone());
        }

        // An import may have loaded a handler for the same event.
        failed_events.retain(|event| !handlers.iter().any(|handler| &handler.event == event));
        let (chords, dropped) = without_failed_handlers(chords, &failed_events);
        if dropped > 0 {
            log::warn!(
                "left out {dropped} chords in {} that need a handler that failed to load",
                pathslug.display()
            );
        }

        log::debug!("finished compiling chords file {}", chords_file.name);

        Ok(CompiledChordsFile {
            name: chords_file.name.clone(),
            pathslug,
            meta: chords_file.meta.clone(),
            handlers,
            executables: chords_file.executables.clone(),
            chords,
            chord_hints,
            placeholders: chords_file.placeholders.clone(),
        })
    }

    /// Gets the chord package that is responsible for handling a specific chord input event
    pub fn create_event_context(&self, event: &ChordInputEvent) -> Option<Arc<ChordPackage>> {
        self.matching_chord_contexts(event)
            .into_iter()
            .find(|(_, reference)| {
                reference
                    .chord
                    .actions
                    .iter()
                    .any(|action| action.trigger() == ChordEventTrigger::Input)
            })
            .map(|(package, _)| package)
    }

    /// Lifecycle events visit all matching chords, in app/global and package priority order.
    pub fn matching_chord_contexts(
        &self,
        event: &ChordInputEvent,
    ) -> Vec<(Arc<ChordPackage>, ChordReference)> {
        let packages = self.packages.read();
        collect_matching_chord_contexts(
            packages.values(),
            event,
            self.handle.app_state().frontmost().chord_file_picker_active(),
        )
    }
}

fn builtin_packages() -> HashSet<String> {
    crate::default_packages::builtin_package_names()
        .inspect_err(|error| log::error!("Failed to read Chord's default packages: {error:#}"))
        .unwrap_or_default()
        .into_iter()
        .filter(|name| name != CORE_CHORD_PACKAGE)
        .collect()
}

/// Returns the loaded names in priority order and the saved library order, including offline
/// packages. Use the previous source-based priorities when migrating an order without core.
fn rank_packages(
    names: impl IntoIterator<Item = String>,
    personal: &[String],
    saved: &[String],
    builtins: &HashSet<String>,
) -> (Vec<String>, Vec<String>) {
    let names = names.into_iter().collect::<HashSet<_>>();
    let mut seen = HashSet::new();
    let mut order = saved
        .iter()
        .filter(|name| seen.insert(name.as_str()))
        .cloned()
        .collect::<Vec<_>>();
    if !order.iter().any(|name| name == CORE_CHORD_PACKAGE) {
        // Legacy orders stored both source groups together but always ranked installed first.
        order.sort_by_key(|name| builtins.contains(name));
        if names.contains(CORE_CHORD_PACKAGE) {
            order.insert(0, CORE_CHORD_PACKAGE.into());
        }
    }

    let in_library = |name: &String| name == CORE_CHORD_PACKAGE || !personal.contains(name);
    // The built-in ones all at once, also those still downloading: which arrives first must not
    // decide which wins.
    let mut new = names
        .union(builtins)
        .filter(|name| in_library(name) && !order.contains(name))
        .cloned()
        .collect::<Vec<_>>();
    new.sort();
    let (new_builtins, new_installed): (Vec<_>, Vec<_>) =
        new.into_iter().partition(|name| builtins.contains(name));
    let install_at = usize::from(order.first().is_some_and(|name| name == CORE_CHORD_PACKAGE));
    order.splice(install_at..install_at, new_installed);
    order.extend(new_builtins);

    let mut ranked = order
        .iter()
        .filter(|name| names.contains(*name) && in_library(name))
        .cloned()
        .collect::<Vec<_>>();
    let personal_at = usize::from(
        ranked
            .first()
            .is_some_and(|name| name == CORE_CHORD_PACKAGE),
    );
    ranked.splice(
        personal_at..personal_at,
        personal
            .iter()
            .filter(|name| *name != CORE_CHORD_PACKAGE && names.contains(*name))
            .cloned(),
    );
    (ranked, order)
}

/// Applies a new order for some packages, such as the loaded ones Settings shows, to the saved
/// order. A saved package missing from `order` stays right after the package it followed.
fn merge_package_order(saved: &[String], order: Vec<String>) -> Vec<String> {
    let given = order.iter().cloned().collect::<HashSet<_>>();
    let mut following = HashMap::<Option<String>, Vec<String>>::new();
    let mut previous = None;
    for name in saved {
        if given.contains(name) {
            previous = Some(name.clone());
        } else {
            following
                .entry(previous.clone())
                .or_default()
                .push(name.clone());
        }
    }
    let mut merged = following.remove(&None).unwrap_or_default();
    for name in order {
        let after = following.remove(&Some(name.clone())).unwrap_or_default();
        merged.push(name);
        merged.extend(after);
    }
    merged
}

fn collect_matching_chord_contexts<'a>(
    packages: impl IntoIterator<Item = &'a Arc<ChordPackage>>,
    event: &ChordInputEvent,
    file_picker_active: bool,
) -> Vec<(Arc<ChordPackage>, ChordReference)> {
    let packages: Vec<_> = packages.into_iter().collect();
    let mut scopes = Vec::new();
    if file_picker_active {
        scopes.push(Some(app_chords_file("com.apple.finder")));
    }
    if let Some(app_id) = event.application_id.as_deref() {
        scopes.push(Some(app_chords_file(app_id)));
    }
    scopes.push(None);
    let typed = TypedKeys::new(&event.input);
    let mut contexts = Vec::new();
    let mut seen = HashSet::new();
    for scope in scopes {
        for package in &packages {
            let matches = match &scope {
                Some(pathslug) => package.chords_in_file(&typed, pathslug),
                None => package.global_chords_for(&typed),
            };
            for reference in matches {
                let identity = (
                    reference.package_name.clone(),
                    reference.chords_file_pathslug.clone(),
                    reference.chord.index,
                    reference.chord.raw_trigger.clone(),
                );
                if seen.insert(identity) {
                    contexts.push((Arc::clone(package), reference));
                }
            }
        }
    }
    // A fallback chord, such as a launcher's `/(.*)`, yields to every ordinary chord in every
    // scope and package. Fallbacks keep the same scope and package order among themselves.
    let (ordinary, fallbacks): (Vec<_>, Vec<_>) = contexts
        .into_iter()
        .partition(|(_, reference)| !reference.chord.fallback);
    ordinary.into_iter().chain(fallbacks).collect()
}

#[cfg(test)]
mod executable_app_ids_tests {
    use super::*;

    fn package(name: &str, files: &[(&str, &str)]) -> Arc<ChordPackage> {
        let compiled_chords_files = files
            .iter()
            .map(|(path, contents)| {
                let parsed: ParsedChordsFile = contents.parse().unwrap();
                let path = PathBuf::from(path);
                let file = CompiledChordsFile {
                    name: parsed.name,
                    pathslug: path.clone(),
                    meta: parsed.meta,
                    handlers: vec![],
                    executables: parsed.executables,
                    chords: parsed.chords,
                    chord_hints: parsed.chord_hints,
                    placeholders: parsed.placeholders,
                };
                (path, file)
            })
            .collect();
        Arc::new(ChordPackage {
            name: name.into(),
            version: None,
            display_name: None,
            js_package: None,
            chords_files: vec![],
            compiled_chords_files,
            global_chords: vec![],
            loading: false,
        })
    }

    #[test]
    fn app_chords_files_claim_executables_in_package_priority_order() {
        let livesplit = package(
            "livesplit",
            &[(
                "chords/org/livesplit/one/macos.toml",
                "name = 'LiveSplit One'\nexecutables = ['LiveSplit One', 'LiveSplit One Nightly']",
            )],
        );
        let later = package(
            "later",
            &[
                (
                    "chords/dev/other/macos.toml",
                    "name = 'Other'\nexecutables = ['LiveSplit One']",
                ),
                // Root and bundled files apply to no app, so they cannot claim executables.
                (
                    "chords/macos.toml",
                    "name = 'Global'\nexecutables = ['Global Tool']",
                ),
                (
                    "chords/@scope/pkg/chords/dev/tool/macos.toml",
                    "name = 'Bundled'\nexecutables = ['Bundled Tool']",
                ),
            ],
        );
        let app_ids = executable_app_ids([&livesplit, &later]);
        assert_eq!(
            app_ids,
            HashMap::from([
                ("LiveSplit One".into(), "org.livesplit.one".into()),
                ("LiveSplit One Nightly".into(), "org.livesplit.one".into()),
            ])
        );
        assert_eq!(
            executable_app_ids([&later, &livesplit])
                .get("LiveSplit One")
                .map(String::as_str),
            Some("dev.other")
        );
    }

    #[test]
    fn chords_file_app_ids_mirror_app_chord_matching() {
        assert_eq!(
            chords_file_app_id(Path::new("chords/com/spotify/client/macos.toml")).as_deref(),
            Some("com.spotify.client")
        );
        assert_eq!(
            chords_file_app_id(Path::new("chords/livesplit_one/macos.toml")).as_deref(),
            Some("livesplit_one")
        );
        for path in [
            "chords/macos.toml",
            "chords/@scope/pkg/chords/com/x/macos.toml",
            "chords/com/x/shared.toml",
        ] {
            assert_eq!(chords_file_app_id(Path::new(path)), None, "{path}");
        }
    }
}

#[cfg(test)]
mod package_rank_tests {
    use super::*;

    fn rank(
        names: &[&str],
        personal: &[&str],
        saved: &[&str],
        builtins: &[&str],
    ) -> (Vec<String>, Vec<String>) {
        let owned = |names: &[&str]| {
            names
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<_>>()
        };
        rank_packages(
            owned(names),
            &owned(personal),
            &owned(saved),
            &owned(builtins).into_iter().collect(),
        )
    }

    #[test]
    fn legacy_order_keeps_existing_priority_when_it_gains_core() {
        let (ranked, order) = rank(
            &[
                "finder",
                "raycast",
                CORE_CHORD_PACKAGE,
                "mine",
                "warp",
                "spotlight",
            ],
            &["mine"],
            &["spotlight", "warp", "finder", "raycast"],
            &["finder", "spotlight"],
        );
        assert_eq!(
            ranked,
            [
                CORE_CHORD_PACKAGE,
                "mine",
                "warp",
                "raycast",
                "spotlight",
                "finder"
            ]
        );
        assert_eq!(
            order,
            [CORE_CHORD_PACKAGE, "warp", "raycast", "spotlight", "finder"]
        );
        let saved = order.iter().map(String::as_str).collect::<Vec<_>>();
        let (ranked_again, saved_again) = rank(
            &[
                "finder",
                "raycast",
                CORE_CHORD_PACKAGE,
                "mine",
                "warp",
                "spotlight",
            ],
            &["mine"],
            &saved,
            &["finder", "spotlight"],
        );
        assert_eq!(ranked_again, ranked);
        assert_eq!(saved_again, order);
    }

    #[test]
    fn new_installs_and_built_ins_preserve_the_custom_order() {
        let (ranked, order) = rank(
            &[
                "warp",
                "raycast",
                "rift",
                "finder",
                "spotlight",
                CORE_CHORD_PACKAGE,
            ],
            &[],
            &["finder", CORE_CHORD_PACKAGE, "warp", "gone"],
            &["finder", "spotlight"],
        );
        assert_eq!(
            ranked,
            [
                "raycast",
                "rift",
                "finder",
                CORE_CHORD_PACKAGE,
                "warp",
                "spotlight"
            ]
        );
        assert_eq!(
            order,
            [
                "raycast",
                "rift",
                "finder",
                CORE_CHORD_PACKAGE,
                "warp",
                "gone",
                "spotlight"
            ]
        );

        let (ranked_again, again) = rank(
            &[
                "warp",
                "raycast",
                "rift",
                "finder",
                "spotlight",
                CORE_CHORD_PACKAGE,
            ],
            &[],
            &order.iter().map(String::as_str).collect::<Vec<_>>(),
            &["finder", "spotlight"],
        );
        assert_eq!(again, order, "a saved order is stable");
        assert_eq!(ranked_again, ranked);
    }

    #[test]
    fn built_ins_rank_the_same_whichever_downloads_first() {
        let builtins = ["finder", "menu", "spotlight"];
        let all = [CORE_CHORD_PACKAGE, "finder", "menu", "spotlight"];
        let (ranked, order) = rank(&all, &[], &[], &builtins);
        for first in builtins {
            let (_, early) = rank(&[CORE_CHORD_PACKAGE, first], &[], &[], &builtins);
            let early = early.iter().map(String::as_str).collect::<Vec<_>>();
            assert_eq!(rank(&all, &[], &early, &builtins), (ranked.clone(), order.clone()));
        }
    }

    #[test]
    fn personal_packages_keep_their_folder_order_when_core_moves() {
        let (ranked, order) = rank(
            &["mine", CORE_CHORD_PACKAGE, "warp", "work", "finder"],
            &["mine", "work"],
            &["finder", "warp", "work", "warp", CORE_CHORD_PACKAGE, "mine"],
            &["finder"],
        );
        assert_eq!(
            ranked,
            ["mine", "work", "finder", "warp", CORE_CHORD_PACKAGE]
        );
        assert_eq!(
            order,
            ["finder", "warp", "work", CORE_CHORD_PACKAGE, "mine"],
            "duplicates are dropped"
        );
    }

    #[test]
    fn reordering_loaded_packages_keeps_offline_ones_beside_their_neighbors() {
        let saved =
            ["offline-first", "warp", "offline-a", "raycast", "offline-b"].map(String::from);
        let merged = merge_package_order(&saved, vec!["raycast".into(), "warp".into()]);
        assert_eq!(
            merged,
            ["offline-first", "raycast", "offline-b", "warp", "offline-a"]
        );
    }
}

#[cfg(test)]
mod file_picker_tests {
    use super::*;
    use crate::models::Key;

    fn package(name: &str, app_id: &str, bindings: &str) -> Arc<ChordPackage> {
        let parsed: ParsedChordsFile = format!("name = '{name}'\n[chords]\n{bindings}")
            .parse()
            .unwrap();
        let path = PathBuf::from(format!("chords/{}/macos.toml", app_id.replace('.', "/")));
        let file = CompiledChordsFile {
            name: parsed.name,
            pathslug: path.clone(),
            meta: parsed.meta,
            chords: parsed.chords,
            chord_hints: parsed.chord_hints,
            placeholders: parsed.placeholders,
            handlers: vec![],
            executables: parsed.executables,
        };
        Arc::new(ChordPackage {
            name: name.into(),
            version: None,
            display_name: None,
            js_package: None,
            chords_files: vec![],
            compiled_chords_files: HashMap::from([(path, file)]),
            global_chords: vec![],
            loading: false,
        })
    }

    fn event(input: &str, app: &str) -> ChordInputEvent {
        ChordInputEvent {
            input: Key::parse_sequence(input).unwrap(),
            application_id: Some(app.into()),
            ..Default::default()
        }
    }

    #[test]
    fn picker_precedes_host_app_and_global_even_when_finder_package_is_last() {
        let mut host = package(
            "host",
            "dev.fixture",
            "gh = { name = 'Host', shortcut = 'cmd+h' }",
        );
        let finder = package(
            "finder",
            "com.apple.finder",
            "gh = { name = 'Home', shortcut = 'cmd+shift+h' }",
        );
        let mut global = host
            .matching_app_chords(&event("gh", "dev.fixture"))
            .remove(0);
        global.chord.name = "Global".into();
        global.chords_file_pathslug = PathBuf::from("chords/macos.toml");
        Arc::make_mut(&mut host).global_chords.push(global);
        let input = event("gh", "dev.fixture");
        let matches = collect_matching_chord_contexts([&host, &finder], &input, true);
        let names: Vec<_> = matches
            .iter()
            .map(|(_, reference)| reference.chord.name.as_str())
            .collect();
        assert_eq!(names, ["Home", "Host", "Global"]);
        assert_eq!(input.application_id.as_deref(), Some("dev.fixture"));
        // The picked shortcut still executes in the real foreground context.
        let task = matches[0]
            .0
            .resolve_task(input, matches[0].1.clone(), 1)
            .unwrap()
            .unwrap();
        assert_eq!(task.event.application_id.as_deref(), Some("dev.fixture"));
    }

    #[test]
    fn leaving_picker_restores_host_priority_and_unmatched_picker_chords_fall_back() {
        let host = package(
            "host",
            "dev.fixture",
            "gh = { name = 'Host', shortcut = 'cmd+h' }\nx = { name = 'Only host', shortcut = 'cmd+x' }",
        );
        let finder = package(
            "finder",
            "com.apple.finder",
            "gh = { name = 'Home', shortcut = 'cmd+shift+h' }",
        );
        for (input, active, expected) in [("gh", false, "Host"), ("x", true, "Only host")] {
            let matches = collect_matching_chord_contexts(
                [&host, &finder],
                &event(input, "dev.fixture"),
                active,
            );
            assert_eq!(matches.len(), 1);
            assert_eq!(matches[0].1.chord.name, expected);
        }
    }

    #[test]
    fn actual_finder_does_not_run_a_binding_twice() {
        let finder = package(
            "finder",
            "com.apple.finder",
            "gh = { name = 'Home', shortcut = 'cmd+shift+h' }",
        );
        let matches =
            collect_matching_chord_contexts([&finder], &event("gh", "com.apple.finder"), true);
        assert_eq!(matches.len(), 1);
    }

    #[test]
    fn picker_context_cannot_override_reserved_core_namespace() {
        // Core-only leading-zero bindings must remain inaccessible to ordinary packages.
        let finder = package(
            "finder",
            "com.apple.finder",
            "gh = { name = 'Home', shortcut = 'cmd+shift+h' }",
        );
        let matches =
            collect_matching_chord_contexts([&finder], &event("0gh", "dev.fixture"), true);
        assert!(matches.is_empty());
    }

    fn global_package(name: &str, bindings: &str) -> Arc<ChordPackage> {
        let parsed: ParsedChordsFile = format!("name = '{name}'\n[chords]\n{bindings}")
            .parse()
            .unwrap();
        let path = PathBuf::from("chords/macos.toml");
        Arc::new(ChordPackage {
            name: name.into(),
            version: None,
            display_name: None,
            js_package: None,
            chords_files: vec![],
            compiled_chords_files: HashMap::new(),
            global_chords: parsed
                .chords
                .into_iter()
                .map(|chord| ChordReference {
                    package_name: name.into(),
                    chords_file_pathslug: path.clone(),
                    chord,
                })
                .collect(),
            loading: false,
        })
    }

    fn names(matches: &[(Arc<ChordPackage>, ChordReference)]) -> Vec<&str> {
        matches
            .iter()
            .map(|(_, reference)| reference.chord.name.as_str())
            .collect()
    }

    #[test]
    fn ordinary_chords_beat_fallbacks_from_higher_ranked_packages() {
        let raycast = global_package(
            "raycast",
            "'/(.*)' = { name = 'Raycast', shell = 'true', fallback = true }",
        );
        let spotlight = global_package(
            "spotlight",
            "'/(.*)' = { name = 'Spotlight', shell = 'true', fallback = true }",
        );
        let finder = global_package("finder", "'/f' = { name = 'Finder', shell = 'true' }");
        let host = package(
            "host",
            "dev.fixture",
            "'/(.*)' = { name = 'Host launcher', shell = 'true', fallback = true }",
        );
        let order = [&host, &raycast, &spotlight, &finder];

        let matches = collect_matching_chord_contexts(order, &event("/f", "dev.fixture"), false);
        assert_eq!(
            names(&matches),
            ["Finder", "Host launcher", "Raycast", "Spotlight"]
        );

        // Fallbacks keep scope and package order: the app's own launcher, then the higher rank.
        let matches = collect_matching_chord_contexts(order, &event("/calc", "dev.fixture"), false);
        assert_eq!(names(&matches), ["Host launcher", "Raycast", "Spotlight"]);
        let matches =
            collect_matching_chord_contexts(order, &event("/calc", "dev.elsewhere"), false);
        assert_eq!(names(&matches), ["Raycast", "Spotlight"]);
    }

    #[test]
    fn a_package_prefers_its_own_ordinary_chord_over_its_fallback() {
        let launcher = global_package(
            "launcher",
            "'/(.*)' = { name = 'Launch', shell = 'true', fallback = true }\n\
             '/f' = { name = 'Finder', shell = 'true' }",
        );
        let input = event("/f", "dev.fixture");
        let resolved = launcher.resolve_chord_from_input_event(&input).unwrap();
        assert_eq!(resolved.chord.name, "Finder");
        let resolved = launcher.resolve_chord_from_input_event(&event("/calc", "dev.fixture"));
        assert_eq!(resolved.unwrap().chord.name, "Launch");
    }
}

#[cfg(test)]
mod worker_scope_tests {
    use super::*;

    fn file(path: &str, handlers: &[&str]) -> (PathBuf, CompiledChordsFile) {
        let parsed: ParsedChordsFile = "name = 'fixture'\n[chords]\n".parse().unwrap();
        let path = PathBuf::from(path);
        let file = CompiledChordsFile {
            name: parsed.name,
            pathslug: path.clone(),
            meta: parsed.meta,
            handlers: handlers
                .iter()
                .map(|id| CompiledChordsFileHandler {
                    event: "run".into(),
                    handler_id: (*id).into(),
                })
                .collect(),
            executables: parsed.executables,
            chords: parsed.chords,
            chord_hints: parsed.chord_hints,
            placeholders: parsed.placeholders,
        };
        (path, file)
    }

    #[test]
    fn chord_mode_starts_the_workers_of_the_frontmost_apps_and_global_chords() {
        let platform = crate::models::CHORDS_FILENAME;
        let global_chord: ParsedChordsFile =
            "name = 'g'\n[chords]\n'/x' = { name = 'X', shell = 'true' }"
                .parse()
                .unwrap();
        let root = format!("chords/{platform}");
        let package = ChordPackage {
            name: "fixture".into(),
            version: None,
            display_name: None,
            js_package: None,
            chords_files: vec![],
            compiled_chords_files: HashMap::from([
                file(&root, &["global"]),
                file(
                    &format!("chords/com/apple/Safari/{platform}"),
                    &["safari", "menu-in-safari"],
                ),
                file(&format!("chords/com/apple/finder/{platform}"), &["finder"]),
                // Only reachable through the files that import it.
                file(
                    &format!("chords/@keychord/chords-menu/{platform}"),
                    &["menu"],
                ),
            ]),
            global_chords: global_chord
                .chords
                .into_iter()
                .map(|chord| ChordReference {
                    package_name: "fixture".into(),
                    chords_file_pathslug: PathBuf::from(&root),
                    chord,
                })
                .collect(),
            loading: false,
        };
        let packages = OrderMap::from([("fixture".to_string(), Arc::new(package))]);
        let ids = |apps: &[&str]| {
            let apps: Vec<String> = apps.iter().map(|app| app.to_string()).collect();
            let mut ids: Vec<String> = handler_ids_for_apps(&packages, &apps).into_iter().collect();
            ids.sort();
            ids
        };
        assert_eq!(
            ids(&["com.apple.Safari"]),
            ["global", "menu-in-safari", "safari"]
        );
        assert_eq!(
            ids(&["com.apple.Safari", "com.apple.finder"]),
            ["finder", "global", "menu-in-safari", "safari"]
        );
        assert_eq!(ids(&["dev.elsewhere"]), ["global"]);
        assert_eq!(ids(&[]), ["global"]);
    }

    #[test]
    fn the_hint_panel_gets_the_frontmost_apps_chords_and_every_files_hints() {
        let chords_file = |path: &str| {
            let parsed: ParsedChordsFile =
                "name = 'f'\n[chords]\nab = { name = 'AB', shell = 'true' }\n'?a' = { name = 'A' }"
                    .parse()
                    .unwrap();
            let path = PathBuf::from(path);
            let file = CompiledChordsFile {
                name: parsed.name,
                pathslug: path.clone(),
                meta: parsed.meta,
                handlers: vec![],
                executables: parsed.executables,
                chords: parsed.chords,
                chord_hints: parsed.chord_hints,
                placeholders: parsed.placeholders,
            };
            (path, file)
        };
        let package = ChordPackage {
            name: "fixture".into(),
            version: None,
            display_name: None,
            js_package: None,
            chords_files: vec![],
            compiled_chords_files: HashMap::from([
                chords_file("chords/macos.toml"),
                chords_file("chords/com/apple/Safari/macos.toml"),
                // The page reads a file's app from its folder, whatever the file's name.
                chords_file("chords/com/apple/Safari/linux.toml"),
                chords_file("chords/com/apple/finder/macos.toml"),
                chords_file("chords/@keychord/chords-menu/macos.toml"),
            ]),
            global_chords: vec![],
            loading: false,
        };
        assert!(
            !package
                .compiled_chords_files
                .values()
                .any(|file| file.chord_hints.is_empty())
        );
        let packages = OrderMap::from([("fixture".to_string(), Arc::new(package))]);
        let with_chords = |app: Option<&str>, picker: bool| {
            let packages = hint_panel_packages(&packages, app, picker);
            let files = &packages[0].chords_files;
            assert_eq!(files.len(), 5);
            assert!(files.values().all(|file| file.chord_hints.len() == 1));
            let mut paths: Vec<_> = files
                .iter()
                .filter(|(_, file)| !file.chords.is_empty())
                .map(|(path, _)| path.to_string_lossy().into_owned())
                .collect();
            paths.sort();
            paths
        };
        assert_eq!(
            with_chords(Some("com.apple.Safari"), false),
            [
                "chords/com/apple/Safari/linux.toml",
                "chords/com/apple/Safari/macos.toml"
            ]
        );
        assert_eq!(
            with_chords(Some("com.apple.Safari"), true),
            [
                "chords/com/apple/Safari/linux.toml",
                "chords/com/apple/Safari/macos.toml",
                "chords/com/apple/finder/macos.toml"
            ]
        );
        assert!(with_chords(None, false).is_empty());
        assert!(with_chords(Some("dev.elsewhere"), false).is_empty());
    }
}
