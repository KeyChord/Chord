use super::FilePathslug;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use typeshare::typeshare;

/// Mapping of all the relevant files for a chord package.
///
/// The on-disk location is kept out of the serialized form so the frontend never learns
/// where a package is installed; the engines need it (`root`) to import modules from disk.
#[typeshare]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RawChordPackage {
    /// The dirname is needed for inferring the chord package name when package.json isn't present
    pub dirname: String,
    /// Absolute path of the package directory.
    #[serde(skip)]
    #[typeshare(skip)]
    pub root: PathBuf,
    pub package_json_contents: Option<String>,

    pub chords_files_contents: HashMap<FilePathslug, String>,
    pub js_files_contents: HashMap<FilePathslug, String>,
    pub bin_files_contents: HashMap<FilePathslug, Vec<u8>>,
}

impl RawChordPackage {
    pub fn package_name(&self) -> String {
        if let Ok(Some(name)) = self.package_manifest_field("name").inspect_err(|_| {
            log::error!("failed to infer package name from package.json, falling back to dirname")
        }) {
            name
        } else {
            self.dirname.clone()
        }
    }

    pub fn package_version(&self) -> Option<String> {
        self.package_json_contents
            .as_deref()
            .and_then(Self::manifest_version)
    }

    /// The manifest's `displayName`, as a VS Code extension declares one.
    pub fn package_display_name(&self) -> Option<String> {
        self.package_json_contents
            .as_deref()
            .and_then(Self::manifest_display_name)
    }

    pub(crate) fn manifest_display_name(contents: &str) -> Option<String> {
        Self::read_manifest_field(contents, "displayName")
            .ok()
            .flatten()
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
    }

    pub(crate) fn manifest_version(contents: &str) -> Option<String> {
        Self::read_manifest_field(contents, "version")
            .ok()
            .flatten()
            .filter(|version| !version.trim().is_empty())
    }

    fn package_manifest_field(&self, field: &str) -> anyhow::Result<Option<String>> {
        match &self.package_json_contents {
            Some(contents) => Self::read_manifest_field(contents, field),
            None => Ok(None),
        }
    }

    fn read_manifest_field(contents: &str, field: &str) -> anyhow::Result<Option<String>> {
        let json: serde_json::Value = serde_json::from_str(contents)?;
        Ok(json
            .get(field)
            .and_then(|value| value.as_str())
            .map(str::to_owned))
    }
}
