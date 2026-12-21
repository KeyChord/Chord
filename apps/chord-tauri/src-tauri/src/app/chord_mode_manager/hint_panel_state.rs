use crate::app::chord_package_manager::ChordPackageManager;
use crate::state::{
    ChordPackageManagerObservable, FrontmostObservable, HintPanelObservable, HintPanelState,
    Observable,
};
use anyhow::Result;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// Keeps `HintPanelState` to what the panel draws for the frontmost app, recomputing it
/// when that app or the packages change.
pub fn feed_hint_panel(
    handle: &AppHandle,
    hint_panel: HintPanelObservable,
    frontmost: &FrontmostObservable,
    packages: &ChordPackageManagerObservable,
) -> Result<()> {
    let refresh = {
        let handle = handle.clone();
        let frontmost = frontmost.provide();
        Arc::new(move || {
            // Packages load after setup; their first load refreshes this again.
            let Some(manager) = handle.try_state::<ChordPackageManager>() else {
                return;
            };
            // Both are read inside the update, so of an app switch and a reload that happen
            // together, whichever is drawn last has seen the other.
            let update = hint_panel.try_set_state(|_| {
                let frontmost = frontmost.get_state()?;
                Ok(HintPanelState {
                    packages: manager.hint_panel_packages(
                        frontmost.chord_application(),
                        frontmost.chord_file_picker_active(),
                    ),
                })
            });
            if let Err(error) = update {
                log::error!("Failed to update the Hint Panel's chords: {error:#}");
            }
        })
    };
    frontmost.subscribe({
        let refresh = refresh.clone();
        Arc::new(move |_, _| refresh())
    })?;
    packages.subscribe(Arc::new(move |_, _| refresh()))?;
    Ok(())
}
