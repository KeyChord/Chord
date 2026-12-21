use crate::app::chord_package_manager::{ChordPackage, PersonalPackageState, ThirdPartyPackage};
use crate::define_observable;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use typeshare::typeshare;

#[allow(dead_code)]
struct ChordPackageInfo {
    name: String,
}

#[typeshare]
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChordPackageManagerState {
    /// Loaded packages in descending priority order.
    pub packages: Vec<Arc<ChordPackage>>,
    /// Names of packages included in Chord’s default catalog.
    pub builtin_packages: Vec<String>,
    /// Problems from the last reload, by package name. Files that failed are left out of their
    /// package, which otherwise stays loaded.
    pub errors: HashMap<String, Vec<String>>,
    /// The folders in `~/.chord/packages`, in priority order.
    pub personal_packages: Vec<PersonalPackageState>,
    /// Packages outside the official namespace, including those blocked pending approval.
    pub third_party_packages: Vec<ThirdPartyPackage>,
    /// The GitHub repository (slug) each package installed from one came from, by package name.
    pub package_repos: HashMap<String, String>,
}

define_observable! {
    pub struct ChordPackageManagerObservable(ChordPackageManagerState);
    id: "chord-package-manager";
}
