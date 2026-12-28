//! The first load, with stand-ins for the package workers.
use super::*;
use crate::app::chord_package_manager::PackageStore;
use tokio::sync::Semaphore;

/// Every sixth or so handler fails to load, always the same ones.
fn register(package: &str, event: &str) -> FakeRegistration {
    let sum: usize = package.bytes().chain(event.bytes()).map(usize::from).sum();
    let result = if sum.is_multiple_of(6) {
        Err(anyhow::anyhow!("fixture"))
    } else {
        Ok(format!("{package}:{event}"))
    };
    Box::pin(async move { result })
}

/// A package as the first load publishes it, and as it is once its handlers have registered.
pub(crate) struct Phases {
    pub early: Arc<ChordPackage>,
    pub done: Arc<ChordPackage>,
}

fn parse(package: RawChordPackage) -> ParsedPackage {
    let files: HashSet<_> = package.js_files_contents.keys().cloned().collect();
    let js_package = (!files.is_empty())
        .then(|| ChordJsPackage::fake(package.package_name(), files, package.root.clone()));
    let settings = PackagePlaceholderSettings {
        default_global_prefix: ';',
        assigned: Default::default(),
    };
    ChordPackageManager::parse_package(package, js_package, &settings)
}

async fn phases(package: RawChordPackage) -> Phases {
    let parsed = parse(package);
    let (early, _) = ChordPackageManager::compile_package(&parsed, Handlers::Pending).await;
    let (done, _) = ChordPackageManager::compile_package(&parsed, Handlers::Fake(register)).await;
    assert!(!done.loading);
    Phases {
        early: Arc::new(early),
        done: Arc::new(done),
    }
}

/// A package with one root chords file and, for its handlers, `js/run.js`.
fn raw(name: &str, chords: &str) -> RawChordPackage {
    RawChordPackage {
        dirname: name.into(),
        root: PathBuf::from("/fixture"),
        package_json_contents: None,
        chords_files_contents: HashMap::from([(
            Path::new("chords").join(crate::models::CHORDS_FILENAME),
            format!("name = '{name}'\n{chords}"),
        )]),
        js_files_contents: HashMap::from([("js/run.js".into(), String::new())]),
        bin_files_contents: HashMap::new(),
    }
}

pub(crate) async fn fixture(name: &str, chords: &str) -> Phases {
    phases(raw(name, chords)).await
}

/// The packages of a `chords` checkout, read through a temporary store.
pub(crate) async fn checkout(packages: &Path) -> Vec<Phases> {
    let root = std::env::temp_dir().join(format!("chord-loading-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let store = PackageStore::new(std::fs::canonicalize(&root).unwrap());
    let mut sources: Vec<_> = std::fs::read_dir(packages)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.join("package.json").is_file())
        .collect();
    sources.sort();
    let mut loaded = Vec::new();
    for source in sources {
        loaded.push(phases(store.import_package(&source).unwrap()).await);
    }
    std::fs::remove_dir_all(root).unwrap();
    loaded
}

pub(crate) fn matching(
    packages: &[Arc<ChordPackage>],
    event: &ChordInputEvent,
    file_picker_active: bool,
) -> Vec<(Arc<ChordPackage>, ChordReference)> {
    collect_matching_chord_contexts(packages, event, file_picker_active)
}

const JS: &str = "[on.run]\nfile = 'run.js'\n[chords]\n\
    '/s' = { name = 'S', shell = 'true' }\n'/j' = { name = 'J', '@input:run' = [] }";

/// What `publish` got: the loading packages in order, and how many had problems.
type Published = Mutex<Vec<(Vec<(String, bool)>, usize)>>;

async fn first_load(
    names: &[&str],
    handlers: Handlers,
    stalled_after: Duration,
    published: &Published,
) -> (LoadedPackages, PackageErrors, Result<()>) {
    let mut packages = OrderMap::new();
    let mut errors = HashMap::new();
    let mut unregistered = Vec::new();
    for name in names {
        let chords = if name.starts_with("plain") {
            "[chords]\n'/p' = { name = 'P', shell = 'true' }"
        } else {
            JS
        };
        let parsed = parse(raw(name, chords));
        let (package, package_errors) =
            ChordPackageManager::compile_package(&parsed, Handlers::Pending).await;
        assert_eq!(package_errors, Vec::<String>::new());
        if package.loading {
            unregistered.push(parsed);
        }
        packages.insert(name.to_string(), Arc::new(package));
    }
    let result = register_handlers(
        &mut packages,
        &mut errors,
        unregistered,
        Arc::new(Semaphore::new(4)),
        handlers,
        stalled_after,
        |packages, errors| {
            let packages = packages
                .values()
                .map(|package| (package.name.clone(), package.loading))
                .collect();
            let failed = errors.values().filter(|errors| !errors.is_empty()).count();
            published.lock().push((packages, failed));
        },
    )
    .await;
    (packages, errors, result)
}

fn states(packages: &[(&str, bool)]) -> Vec<(String, bool)> {
    packages
        .iter()
        .map(|(name, loading)| (name.to_string(), *loading))
        .collect()
}

#[tokio::test]
async fn healthy_packages_are_published_once_before_their_handlers() {
    let published = Published::default();
    let handlers = Handlers::Fake(|package, _| {
        let id = package.to_string();
        Box::pin(async move { Ok(id) })
    });
    let (packages, _, result) = {
        let stalled_after = Duration::from_secs(60);
        first_load(&["b", "plain", "a"], handlers, stalled_after, &published).await
    };
    result.unwrap();
    let early = states(&[("b", true), ("plain", false), ("a", true)]);
    assert_eq!(*published.lock(), [(early, 0)]);
    assert_eq!(packages.keys().collect::<Vec<_>>(), ["b", "plain", "a"]);
    assert!(packages.values().all(|package| !package.loading));
    assert_eq!(
        handler_ids(&packages),
        HashSet::from(["a".into(), "b".into()])
    );
}

#[tokio::test]
async fn a_stuck_package_holds_up_only_its_own_chords() {
    let published = Published::default();
    let handlers = Handlers::Fake(|package, _| {
        let package = package.to_string();
        Box::pin(async move {
            match package.as_str() {
                "stuck" => {
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    anyhow::bail!("timed out")
                }
                "broken" => anyhow::bail!("crashed"),
                _ => Ok(package),
            }
        })
    });
    let stalled_after = Duration::from_millis(200);
    let names = ["stuck", "a", "broken"];
    let (packages, errors, result) = first_load(&names, handlers, stalled_after, &published).await;
    result.unwrap();
    let published = published.into_inner();
    let waiting = states(&[("stuck", true), ("a", true), ("broken", true)]);
    let stalled = states(&[("stuck", true), ("a", false), ("broken", false)]);
    assert_eq!(published.first(), Some(&(waiting, 0)));
    assert_eq!(published.last(), Some(&(stalled, 1)));
    // The caller publishes this: a chord whose handler failed is gone, the others stay.
    assert_eq!(errors["stuck"].len(), 1);
    let names = |package: &str| {
        let chords = packages[package].global_chords.iter();
        let mut names: Vec<_> = chords.map(|chord| chord.chord.name.as_str()).collect();
        names.sort();
        names
    };
    assert_eq!(names("stuck"), ["S"]);
    assert_eq!(names("broken"), ["S"]);
    assert_eq!(names("a"), ["J", "S"]);
}

#[tokio::test]
async fn slow_packages_do_not_each_cause_a_publish() {
    let published = Published::default();
    // Forty packages, four at a time, each taking longer than a stall.
    let handlers = Handlers::Fake(|package, _| {
        let id = package.to_string();
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            Ok(id)
        })
    });
    let names: Vec<_> = (0..40).map(|index| format!("p{index}")).collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    let stalled_after = Duration::from_millis(5);
    let start = std::time::Instant::now();
    let (packages, _, result) = first_load(&names, handlers, stalled_after, &published).await;
    let elapsed = start.elapsed();
    result.unwrap();
    assert!(packages.values().all(|package| !package.loading));
    // Each wait was twice as long as the one before, and all of them fit in the load.
    let stalls = published.lock().len() - 1;
    assert!(stalls > 0);
    assert!(
        stalled_after * ((1 << stalls) - 1) <= elapsed,
        "{stalls} stalls"
    );
}

#[tokio::test]
async fn a_panic_while_registering_fails_the_load() {
    let published = Published::default();
    let handlers = Handlers::Fake(|_, _| Box::pin(async { panic!("fixture") }));
    let (_, _, result) = first_load(&["a"], handlers, STALLED_AFTER, &published).await;
    assert!(result.is_err());
}
