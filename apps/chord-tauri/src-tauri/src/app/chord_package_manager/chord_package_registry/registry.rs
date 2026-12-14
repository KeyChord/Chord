use super::ConfigPackageRegistry;
use super::LocalPackageRegistry;
use super::{PersonalPackageRegistry, PersonalPackageState};
use super::git::GitChordPackageRegistry;
use crate::app::state::AppSingleton;
use crate::models::RawChordPackage;
use crate::state::GitReposObservable;
use anyhow::Result;
use nject::injectable;
use std::collections::HashMap;
use tauri::AppHandle;

#[injectable]
pub struct ChordPackageRegistry {
    pub config: ConfigPackageRegistry,
    pub git: GitChordPackageRegistry,
    pub local: LocalPackageRegistry,
    pub personal: PersonalPackageRegistry,
    pub trust: super::PackageTrustRegistry,
}

pub struct ImportedPackages {
    pub packages: HashMap<String, RawChordPackage>,
    /// The folders in `~/.chord/packages`, in priority order.
    pub personal: Vec<PersonalPackageState>,
    pub third_party: Vec<super::ThirdPartyPackage>,
    /// The repository (slug) each package installed from GitHub came from, unless a package
    /// from a later source replaced it.
    pub repos: HashMap<String, String>,
}

impl ChordPackageRegistry {
    /// Default config packages have the lowest priority, followed by GitHub, local folders, and
    /// finally the folders in `~/.chord/packages`, including links to other folders there.
    pub fn import_all_packages(&self) -> anyhow::Result<ImportedPackages> {
        let mut packages = HashMap::new();
        let store = self.local.package_store()?;
        let approvals = self.trust.approvals()?;
        let mut third_party = Vec::new();
        let mut merge = |mut source| -> anyhow::Result<()> {
            third_party.extend(super::trust::filter_packages(&store, &mut source, &approvals)?);
            packages.extend(source);
            Ok(())
        };
        merge(self.config.import_all_packages()?)?;
        let (git_packages, mut repos) = self.git.import_packages()?;
        let git_roots = git_packages
            .iter()
            .map(|(name, package)| (name.clone(), package.root.clone()))
            .collect::<HashMap<_, _>>();
        merge(git_packages)?;
        merge(self.local.import_all_packages()?)?;
        let (personal_packages, personal) = self.personal.import_packages()?;
        merge(personal_packages)?;
        third_party.sort_by(|a, b| a.path.cmp(&b.path));
        third_party.dedup_by(|a, b| a.identity == b.identity);

        super::core::protect_core_package(&mut packages, &self.local.package_store()?)?;
        repos.retain(|name, _| {
            packages
                .get(name)
                .is_some_and(|package| git_roots.get(name) == Some(&package.root))
        });

        Ok(ImportedPackages {
            packages,
            personal,
            third_party,
            repos,
        })
    }
}
