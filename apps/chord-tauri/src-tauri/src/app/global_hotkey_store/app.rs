use crate::app::AppSingleton;
use crate::app::global_hotkey_store::global_hotkey_store::GlobalHotkeyStore;
use nject::provider;
use tauri::AppHandle;

#[provider]
pub struct GlobalHotkeyStoreProvider {
    #[provide(AppHandle, |h| h.clone())]
    pub handle: AppHandle,
}

impl AppSingleton for GlobalHotkeyStore {}
