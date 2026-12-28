use crate::app::chord_runner::ChordActionTaskRunner;
use crate::app::state::AppSingleton;
use nject::provider;
use tauri::AppHandle;

#[provider]
pub struct ChordActionTaskRunnerProvider {
    #[provide(AppHandle, |v| v.clone())]
    pub handle: AppHandle,
}

impl AppSingleton for ChordActionTaskRunner {}
