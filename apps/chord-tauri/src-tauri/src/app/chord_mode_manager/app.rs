use crate::app::AppSingleton;
use crate::app::chord_mode_manager::ChordModeManager;
use crate::state::{
    ChordExecutionObservable, ChordInputObservable, ChordMacrosObservable, ChordPanelObservable,
};
use anyhow::Result;
use nject::provider;
use tauri::AppHandle;

#[provider]
pub struct ChordModeManagerProvider {
    #[provide(ChordPanelObservable, |v| v.provide())]
    pub chord_panel_observable: ChordPanelObservable,

    #[provide(ChordInputObservable, |v| v.provide())]
    pub chord_input_observable: ChordInputObservable,

    #[provide(ChordExecutionObservable, |v| v.provide())]
    pub chord_execution_observable: ChordExecutionObservable,

    #[provide(ChordMacrosObservable, |v| v.provide())]
    pub chord_macros_observable: ChordMacrosObservable,

    #[provide(AppHandle, |v| v.clone())]
    pub handle: AppHandle,
}

impl AppSingleton for ChordModeManager {
    fn init(&self) -> Result<()> {
        self.init()
    }
}
