use crate::json_store::{JsonStore, JsonStoreExt};
use crate::state::{ChordPackageStoreObservable, ChordPackageStoreState, Observable};
use anyhow::Result;
use nject::injectable;
use std::sync::Arc;
use tauri::AppHandle;

const ORDER_KEY: &str = "order";

/// The user's ranking of packages in the Chord library, by name, highest first.
#[injectable]
pub struct ChordPackageStore {
    handle: AppHandle,
    observable: ChordPackageStoreObservable,
}

impl ChordPackageStore {
    fn store(&self) -> Result<Arc<JsonStore>> {
        self.handle.json_store("chord-package-order.json")
    }

    /// Names in the saved order, including packages that are not loaded right now (an
    /// unmounted local folder keeps its place for when it comes back).
    pub fn order(&self) -> Result<Vec<String>> {
        Ok(self.store()?.read(ORDER_KEY).unwrap_or_default())
    }

    pub fn set_order(&self, order: Vec<String>) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        let order: Vec<String> = order
            .into_iter()
            .filter(|name| seen.insert(name.clone()))
            .collect();
        if order == self.order()? {
            return Ok(());
        }
        self.store()?.set(ORDER_KEY, &order)?;
        self.observable
            .set_state(|_| ChordPackageStoreState { order })?;
        Ok(())
    }

    pub(super) fn publish(&self) -> Result<()> {
        let order = self.order()?;
        self.observable
            .set_state(|_| ChordPackageStoreState { order })?;
        Ok(())
    }
}
