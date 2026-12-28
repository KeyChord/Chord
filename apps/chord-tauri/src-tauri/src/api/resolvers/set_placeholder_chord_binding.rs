use crate::api::{ApiImpl, AppResult};
use crate::app::AppHandleExt;
use crate::app::placeholder_chord_store::{
    PlaceholderChordStoreEntry, PlaceholderChordStoreKey, normalize_placeholder_sequence,
};
use std::path::Path;

/// Saves the user's value for `<placeholder>` in one package's chords file and reloads, so its
/// chords use the new keys.
pub async fn set_placeholder_chord_binding(
    api: ApiImpl,
    package_name: String,
    pathslug: String,
    placeholder: String,
    sequence: String,
) -> AppResult<()> {
    let handle = api.handle()?;
    let app_state = handle.app_state();
    let manager = app_state.chord_package_manager();
    let sequence = normalize_placeholder_sequence(&sequence)?;
    let package = manager.get_package_by_name(&package_name);
    if let Some(declared) = package
        .as_ref()
        .and_then(|package| package.compiled_chords_files.get(Path::new(&pathslug)))
        .and_then(|file| {
            file.placeholders
                .iter()
                .find(|item| item.name == placeholder)
        })
    {
        declared.validate_assigned(&sequence)?;
    }
    let key = PlaceholderChordStoreKey {
        package: package_name,
        file: pathslug,
        placeholder,
    };
    app_state
        .placeholder_chord_store()
        .set(key, PlaceholderChordStoreEntry { sequence })?;
    manager.reload_all().await?;

    Ok(())
}
