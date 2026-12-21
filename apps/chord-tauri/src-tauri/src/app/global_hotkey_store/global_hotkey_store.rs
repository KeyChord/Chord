use crate::json_store::{JsonStore, JsonStoreExt};
use anyhow::{Context, Result};
use nject::injectable;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tauri::AppHandle;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GlobalHotkeyStoreEntry {
    pub bundle_id: String,
    pub hotkey_id: String,
}

#[injectable]
#[derive(Clone)]
pub struct GlobalHotkeyStore {
    pub handle: AppHandle,
}

#[derive(Debug)]
#[taurpc::ipc_type]
#[serde(rename_all = "camelCase")]
pub struct GlobalShortcutMappingInfo {
    pub shortcut: String,
    pub bundle_id: String,
    pub hotkey_id: String,
}

impl GlobalHotkeyStore {
    fn store(&self) -> Result<Arc<JsonStore>> {
        self.handle.json_store("global-hotkeys.json")
    }

    pub fn entries(&self) -> Result<HashMap<String, GlobalHotkeyStoreEntry>> {
        Ok(self
            .store()?
            .values()
            .into_iter()
            .filter_map(|(shortcut, entry)| Some((shortcut, serde_json::from_value(entry).ok()?)))
            .collect())
    }

    pub fn entry(&self, shortcut: &str) -> Result<Option<GlobalHotkeyStoreEntry>> {
        Ok(self.store()?.read(shortcut))
    }

    pub fn set(&self, shortcut: &str, entry: GlobalHotkeyStoreEntry) -> Result<()> {
        self.store()?.set(shortcut, entry)
    }

    pub fn remove(&self, shortcut: &str) -> Result<()> {
        self.store()?.remove(shortcut)
    }

    pub fn update_shortcut(&self, old_shortcut: &str, new_shortcut: &str) -> Result<()> {
        self.store()?.update(|entries| {
            let entry = entries
                .remove(old_shortcut)
                .context("global shortcut mapping not found")?;
            anyhow::ensure!(
                !entries.contains_key(new_shortcut),
                "shortcut is already assigned"
            );
            entries.insert(new_shortcut.to_owned(), entry);
            Ok(())
        })
    }
}
