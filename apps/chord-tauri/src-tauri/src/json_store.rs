//! What Chord remembers between launches: small JSON objects, one file each, in the app's data
//! folder.
//!
//! A change is saved before it takes effect, and replaces the file as a whole. So memory never
//! holds what the disk doesn't, a crash or a full disk leaves the previous file, and nothing is
//! written at exit.

use anyhow::{Context, Result};
use parking_lot::Mutex;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Manager};

pub type JsonValues = BTreeMap<String, Value>;

/// Every opened store, so each file has one owner.
pub struct JsonStores {
    dir: PathBuf,
    open: Mutex<HashMap<String, Arc<JsonStore>>>,
}

impl JsonStores {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            open: Mutex::default(),
        }
    }

    fn store(&self, file: &str) -> Result<Arc<JsonStore>> {
        let mut open = self.open.lock();
        if let Some(store) = open.get(file) {
            return Ok(store.clone());
        }
        let store = Arc::new(JsonStore::open(self.dir.join(file))?);
        open.insert(file.to_owned(), store.clone());
        Ok(store)
    }
}

pub trait JsonStoreExt {
    /// The store kept in this file, read the first time it's asked for.
    fn json_store(&self, file: &str) -> Result<Arc<JsonStore>>;
}

impl JsonStoreExt for AppHandle {
    fn json_store(&self, file: &str) -> Result<Arc<JsonStore>> {
        self.try_state::<JsonStores>()
            .context("Chord's saved state is not available yet")?
            .store(file)
    }
}

pub struct JsonStore {
    path: PathBuf,
    values: Mutex<JsonValues>,
}

impl JsonStore {
    /// A file that isn't a JSON object, such as one cut short by a crash, is kept aside under
    /// another name and the store starts empty, so it can't keep Chord from starting.
    pub(crate) fn open(path: PathBuf) -> Result<Self> {
        let values = match fs::read(&path) {
            Ok(contents) => serde_json::from_slice(&contents).or_else(|error| {
                log::error!("Starting over with {}: {error}", path.display());
                if !contents.is_empty() {
                    keep_aside(&path)?;
                }
                anyhow::Ok(JsonValues::new())
            })?,
            Err(error) if error.kind() == ErrorKind::NotFound => JsonValues::new(),
            Err(error) => {
                return Err(error).with_context(|| format!("Could not read {}", path.display()));
            }
        };
        Ok(Self {
            path,
            values: Mutex::new(values),
        })
    }

    /// Whether anything was ever saved.
    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    pub fn values(&self) -> JsonValues {
        self.values.lock().clone()
    }

    /// The value saved under `key`. One this version can't read, say from a newer Chord, counts
    /// as not saved, so it costs that one setting rather than all of them.
    pub fn read<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        let value = self.values.lock().get(key).cloned()?;
        serde_json::from_value(value)
            .inspect_err(|error| {
                log::warn!("Ignoring `{key}` in {}: {error}", self.path.display());
            })
            .ok()
    }

    pub fn set(&self, key: &str, value: impl Serialize) -> Result<()> {
        let value = serde_json::to_value(value)?;
        self.update(|values| {
            values.insert(key.to_owned(), value);
            Ok(())
        })
    }

    pub fn remove(&self, key: &str) -> Result<()> {
        self.update(|values| {
            values.remove(key);
            Ok(())
        })
    }

    /// Makes several changes as one. An error, from `change` or from saving, leaves everything as
    /// it was.
    pub fn update<R>(&self, change: impl FnOnce(&mut JsonValues) -> Result<R>) -> Result<R> {
        let mut values = self.values.lock();
        let mut next = values.clone();
        let result = change(&mut next)?;
        if next != *values {
            replace_file(&self.path, &serde_json::to_vec_pretty(&next)?)
                .with_context(|| format!("Could not save {}", self.path.display()))?;
            *values = next;
        }
        Ok(result)
    }
}

fn keep_aside(path: &Path) -> Result<()> {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let copy = path.with_extension(format!("unreadable-{seconds}.json"));
    fs::copy(path, &copy).with_context(|| format!("Could not keep {}", path.display()))?;
    log::error!("Kept what it held in {}", copy.display());
    Ok(())
}

/// Replaces a file's contents as a whole: a reader, or a crash, sees the old file or the new one.
pub fn replace_file(path: &Path, contents: &[u8]) -> Result<()> {
    // Write through a link, so a settings file the user keeps elsewhere stays linked.
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let dir = path.parent().context("The file has no folder")?;
    fs::create_dir_all(dir)?;
    let temporary = dir.join(format!(".chord-{}.tmp", uuid::Uuid::new_v4()));
    let write = || -> std::io::Result<()> {
        let mut file = fs::File::create_new(&temporary)?;
        if let Ok(existing) = fs::metadata(&path) {
            file.set_permissions(existing.permissions())?;
        }
        file.write_all(contents)?;
        order_before_rename(&file)?;
        drop(file);
        fs::rename(&temporary, &path)
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })?;
    Ok(())
}

/// Makes sure a crash can't leave the renamed file without its contents. On macOS `sync_all`
/// waits until the drive has emptied its cache, which takes long on a busy one; a barrier only
/// keeps the drive from writing the rename first.
fn order_before_rename(file: &fs::File) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_BARRIERFSYNC) } != -1 {
            return Ok(());
        }
    }
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("chord-store-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn open(&self) -> JsonStore {
            JsonStore::open(self.0.join("state.json")).unwrap()
        }
        fn files(&self) -> Vec<String> {
            let mut files: Vec<_> = fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            files.sort();
            files
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_change_is_on_disk_at_once_and_reading_writes_nothing() {
        let folder = Folder::new();
        let store = folder.open();
        assert_eq!(store.read::<bool>("sounds"), None);
        store.remove("sounds").unwrap();
        // Nothing changed, so a first launch leaves no trace of having asked.
        assert!(!store.exists() && folder.files().is_empty());
        store.set("sounds", true).unwrap();
        assert_eq!(folder.open().read::<bool>("sounds"), Some(true));
        assert_eq!(folder.files(), ["state.json"]);
    }

    #[test]
    fn a_failed_change_leaves_memory_and_disk_as_they_were() {
        let folder = Folder::new();
        let store = folder.open();
        store.set("layout", "top").unwrap();
        let rejected = store.update(|values| {
            values.insert("layout".into(), "bottom".into());
            anyhow::bail!("not allowed") as Result<()>
        });
        assert!(rejected.is_err());
        // A folder in the file's place can't be replaced by a file.
        fs::remove_file(folder.0.join("state.json")).unwrap();
        fs::create_dir_all(folder.0.join("state.json/occupied")).unwrap();
        assert!(store.set("layout", "bottom").is_err());
        assert_eq!(store.read::<String>("layout").as_deref(), Some("top"));
        assert_eq!(folder.files(), ["state.json"]);
    }

    #[test]
    fn an_unreadable_file_is_kept_aside_instead_of_stopping_chord() {
        let folder = Folder::new();
        fs::write(
            folder.0.join("state.json"),
            r#"{"definitions": {"sig": "'he"#,
        )
        .unwrap();
        let store = folder.open();
        assert!(store.values().is_empty());
        store.set("a", 1).unwrap();
        let kept = folder
            .files()
            .into_iter()
            .find(|name| name.contains("unreadable"))
            .unwrap();
        assert!(
            fs::read_to_string(folder.0.join(kept))
                .unwrap()
                .contains("'he")
        );
    }

    #[test]
    fn a_value_of_another_shape_costs_only_itself() {
        let folder = Folder::new();
        let store = folder.open();
        store.set("dock", "sometimes").unwrap();
        store.set("menu", false).unwrap();
        assert_eq!(store.read::<bool>("dock"), None);
        assert_eq!(store.read::<bool>("menu"), Some(false));
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_stays_linked() {
        let folder = Folder::new();
        let kept = Folder::new();
        fs::write(kept.0.join("real.json"), "{}").unwrap();
        std::os::unix::fs::symlink(kept.0.join("real.json"), folder.0.join("state.json")).unwrap();
        folder.open().set("a", 1).unwrap();
        assert!(folder.0.join("state.json").is_symlink());
        assert!(
            fs::read_to_string(kept.0.join("real.json"))
                .unwrap()
                .contains("\"a\"")
        );
    }
}
