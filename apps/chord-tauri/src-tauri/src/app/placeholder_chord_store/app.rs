use crate::app::AppSingleton;
use crate::app::placeholder_chord_store::placeholder_chord_store::PlaceholderChordStore;
use nject::provider;
use tauri::AppHandle;

#[provider]
pub struct PlaceholderChordStoreProvider {
    #[provide(AppHandle, |v| v.clone())]
    pub handle: AppHandle,
}

impl AppSingleton for PlaceholderChordStore {}
