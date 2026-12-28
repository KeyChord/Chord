use crate::models::FilePathslug;
use anyhow::{Context, Result};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use tauri::AppHandle;
use typeshare::typeshare;

#[typeshare]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChordJsPackage {
    pub name: String,
    /// The modules on disk. Bun reads their contents itself.
    #[serde(skip)]
    #[typeshare(skip)]
    files: HashSet<FilePathslug>,
    /// Where the package lives on disk. Not serialized: the frontend must not learn install
    /// paths. Bun imports modules straight from here so `import.meta.dir` is real and Node-API
    /// add-ons can be resolved beside the package.
    #[serde(skip)]
    #[typeshare(skip)]
    root: PathBuf,
    /// Whether a handler might read `this.focusedWindowId` (see `may_read_window`).
    #[serde(skip)]
    #[typeshare(skip)]
    pub reads_window: bool,
}

pub struct ChordJsPackageBuilder {
    name: String,
    root: PathBuf,
    handle: AppHandle,
}

/// Bun may report a module's real path after traversing a package-store symlink. Keep
/// package-relative/native resolution anchored to the registered path inside the store.
pub fn package_module_relative_path(root: &Path, module: &Path) -> Option<PathBuf> {
    module
        .strip_prefix(root)
        .map(Path::to_path_buf)
        .ok()
        .or_else(|| {
            let target = std::fs::canonicalize(root).ok()?;
            module.strip_prefix(target).map(Path::to_path_buf).ok()
        })
}

impl ChordJsPackage {
    pub fn builder(handle: AppHandle, name: &str, root: PathBuf) -> ChordJsPackageBuilder {
        ChordJsPackageBuilder {
            name: name.to_string(),
            root,
            handle,
        }
    }

    #[cfg(test)]
    pub(super) fn fake(name: String, files: HashSet<FilePathslug>, root: PathBuf) -> Self {
        Self {
            name,
            files,
            root,
            reads_window: true,
        }
    }

    /// The package directory on disk.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Absolute paths of every JS file in the package.
    pub fn file_paths(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.files.iter().map(|pathslug| self.root.join(pathslug))
    }

    /// Resolves a handler file to the absolute on-disk path imported by Bun.
    pub fn resolve_file_path(
        &self,
        chords_file_pathslug: &FilePathslug,
        file: &str,
    ) -> Result<Option<PathBuf>> {
        let pathslug = Self::js_pathslug(chords_file_pathslug, file)?;
        Ok(self
            .files
            .contains(&pathslug)
            .then(|| self.root.join(&pathslug)))
    }

    /// The pathslug of handler `file` declared by the chords file at `chords_file_pathslug`.
    fn js_pathslug(chords_file_pathslug: &FilePathslug, file: &str) -> Result<PathBuf> {
        let path = Path::new(chords_file_pathslug.as_os_str());
        let components: Vec<_> = path.components().collect();

        // 1. Determine the JS root based on the directory structure
        let js_root = if components.len() >= 4
            && components[0].as_os_str() == "chords"
            && components[1]
                .as_os_str()
                .to_str()
                .unwrap_or("")
                .starts_with('@')
            && components[3].as_os_str() == "chords"
        {
            // Scoped case: chords/@pkg/name/chords/... -> js/@pkg/name/js
            let pkg_scope = components[1].as_os_str();
            let pkg_name = components[2].as_os_str();

            Path::new("js").join(pkg_scope).join(pkg_name).join("js")
        } else if components.first().map(|c| c.as_os_str()) == Some(std::ffi::OsStr::new("chords"))
        {
            // Standard case: chords/... -> js
            PathBuf::from("js")
        } else {
            anyhow::bail!("Path does not match a recognized chords directory structure");
        };

        // 2. Join the target file (e.g., "file.js") to our resolved root
        Ok(js_root.join(file))
    }
}

/// Resolves a path relative to a module's *logical* package root to a path relative to the
/// on-disk package root.
///
/// A module at `js/menu.js` belongs to the package itself, so `target/x` is `target/x`. A module
/// at `js/@scope/name/js/menu.js` belongs to the vendored package `@scope/name`, whose folders
/// were copied to `js/@scope/name`, `chords/@scope/name` and `target/@scope/name` — so its
/// `target/x` is `target/@scope/name/target/x`. This is what the `chord` module's
/// `import.meta.chord.resolvePackageFile(path)` applies.
pub fn resolve_logical_package_path(module_relpath: &Path, relative: &Path) -> Result<PathBuf> {
    anyhow::ensure!(
        relative.is_relative()
            && relative
                .components()
                .all(|c| matches!(c, Component::Normal(_))),
        "package-relative path {relative:?} must be relative and must not contain `..`"
    );
    let components: Vec<_> = module_relpath.components().collect();
    let vendored = components.len() >= 5
        && components[0].as_os_str() == "js"
        && components[1]
            .as_os_str()
            .to_str()
            .unwrap_or("")
            .starts_with('@')
        && components[3].as_os_str() == "js";
    if !vendored {
        return Ok(relative.to_path_buf());
    }
    let vendor = Path::new(components[1].as_os_str()).join(components[2].as_os_str());
    let mut parts = relative.components();
    let top = parts
        .next()
        .context("package-relative path must not be empty")?;
    Ok(Path::new(top.as_os_str())
        .join(vendor)
        .join(top.as_os_str())
        .join(parts.as_path()))
}

/// Whether a handler of a package with these JS files might read `this.focusedWindowId`.
/// Finding that window waits for the frontmost app, so runs that can't use it skip that.
///
/// False only if no file names the property, every `this` is followed by the name of another
/// property (so it is never passed on, copied or indexed), and all code comes from these files
/// or built-in modules. Comments and strings count as code, which errs towards true.
/// A native add-on function returned as the handler itself, with no JS around it, isn't seen.
pub(super) fn may_read_window(files: &HashMap<FilePathslug, String>) -> bool {
    static TOKENS: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"\b(this|import|from|require|createRequire|eval|Function)\b")
            .expect("the pattern is valid")
    });
    files.iter().any(|(file, source)| {
        let known = |module: &str| is_known_module(files, file, module);
        source.contains("focusedWindowId")
            || TOKENS.find_iter(source).any(|token| {
                let rest = source[token.end()..].trim_start();
                match token.as_str() {
                    "this" => !reads_other_property(rest),
                    // A comment that the native add-on loaders share quotes `require`.
                    "require" | "createRequire" => !rest.starts_with('`'),
                    "eval" | "Function" => rest.starts_with('('),
                    // `import(…)`, with nothing but the module's name.
                    "import" if rest.starts_with('(') => !quoted(rest[1..].trim_start())
                        .is_some_and(|(module, after)| {
                            known(module) && after.trim_start().starts_with(')')
                        }),
                    // `import "…"` or `from "…"`. A comment might hide the name.
                    _ => {
                        rest.starts_with('/')
                            || quoted(rest).is_some_and(|(module, _)| !known(module))
                    }
                }
            })
    })
}

/// Whether `rest`, the code after a `this`, reads one named property of it.
fn reads_other_property(rest: &str) -> bool {
    let Some(rest) = rest.strip_prefix("?.").or_else(|| rest.strip_prefix('.')) else {
        return false;
    };
    let rest = rest.trim_start();
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '$' | '#')))
        .unwrap_or(rest.len());
    // `valueOf()` returns `this`, and a `\u` escape can spell any name.
    !matches!(&rest[..end], "" | "valueOf") && !rest[end..].starts_with('\\')
}

/// The contents of the string literal that `source` starts with, and what follows it.
fn quoted(source: &str) -> Option<(&str, &str)> {
    let quote = source
        .chars()
        .next()
        .filter(|c| matches!(c, '"' | '\'' | '`'))?;
    source[1..].split_once(quote)
}

/// Whether `module`, imported by `importer`, is built in or one of `files`.
fn is_known_module(files: &HashMap<FilePathslug, String>, importer: &Path, module: &str) -> bool {
    if module.starts_with("./") || module.starts_with("../") {
        let mut path = importer.parent().unwrap_or(Path::new("")).to_path_buf();
        for component in Path::new(module).components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir if path.pop() => {}
                Component::Normal(name) => path.push(name),
                _ => return false,
            }
        }
        return files.contains_key(&path);
    }
    // These two can load or make code from elsewhere.
    let loads_code = matches!(module, "node:module" | "node:vm");
    matches!(module, "chord" | "bun")
        || module.starts_with("bun:")
        || (module.starts_with("node:") && !loads_code)
}

impl ChordJsPackageBuilder {
    /// `pinned`: the files on disk can't change until the next load.
    pub async fn load(
        self,
        files: HashMap<FilePathslug, String>,
        pinned: bool,
    ) -> Result<ChordJsPackage> {
        crate::bun_js::package_worker::reset_package(
            self.handle.clone(),
            self.name.clone(),
            self.root.clone(),
        )
        .await?;

        Ok(ChordJsPackage {
            name: self.name,
            // A worker that restarts imports files as they are by then, edits included.
            reads_window: !pinned || may_read_window(&files),
            files: files.into_keys().collect(),
            root: self.root,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reads_window(source: &str) -> bool {
        may_read_window(&HashMap::from([
            ("js/run.js".into(), source.into()),
            ("js/lib/chunk.js".into(), String::new()),
        ]))
    }

    #[test]
    fn handlers_that_cannot_read_the_window_are_recognized() {
        for source in [
            "export default () => () => {}",
            "export default () => function () { return run(this.focusedAppId, this?.input) }",
            "class A { #a = 1; b() { return this.#a + this\n  .c } }",
            r#"import { tap } from "chord"; import "bun:ffi"; import { join } from 'node:path'"#,
            r#"import { a } from "./lib/chunk.js"; const b = () => import("../js/lib/chunk.js")"#,
            "/* `process.dlopen`, not `require` */ new URL('./a.node', import.meta.url)",
        ] {
            assert!(!reads_window(source), "{source}");
        }
    }

    #[test]
    fn any_other_way_to_the_window_counts_as_reading_it() {
        for source in [
            "this.focusedWindowId",
            "const { focusedWindowId } = context",
            // The context goes somewhere that can read any of it.
            "helper(this)",
            "handler.call(this, 1)",
            "JSON.stringify({ ...this })",
            "const self = this;",
            "this[name]",
            "this?.[name]",
            "this /* a */ [name]",
            "this.valueOf()",
            r"this.focused\u0057indowId",
            // Code that isn't in the package's js folder.
            r#"import { wrap } from "helpers""#,
            r#"import wrap from "../src/wrap.js""#,
            r#"import wrap from "../../elsewhere/js/run.js""#,
            r#"import wrap from "./lib/chunk""#,
            r#"import wrap from /* a */ "helpers""#,
            r#"import "/opt/wrap.js""#,
            r##"export * from "#wrap""##,
            r#"import { createRequire } from "node:module""#,
            "import(path)",
            "import(`./${name}.js`)",
            r#"import("./lib/chunk.js" + suffix)"#,
            r#"import.meta.require("helpers")"#,
            r#"require("helpers")"#,
            "eval(code)",
            "new Function(code)",
        ] {
            assert!(reads_window(source), "{source}");
        }
    }

    /// Lists the packages in `CHORD_PACKAGES`, a folder of packages, that count as reading it.
    #[test]
    #[ignore = "needs CHORD_PACKAGES"]
    fn survey_packages_that_may_read_the_window() {
        let folder = std::env::var_os("CHORD_PACKAGES").expect("set CHORD_PACKAGES");
        let packages: Vec<_> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|root| root.join("package.json").exists())
            .map(|root| {
                super::super::LocalPackageRegistry::import_from_local_folder(&root).unwrap()
            })
            .collect();
        let started = std::time::Instant::now();
        let mut reading: Vec<_> = packages
            .iter()
            .filter(|package| may_read_window(&package.js_files_contents))
            .map(|package| package.package_name())
            .collect();
        println!(
            "{} packages checked in {:?}",
            packages.len(),
            started.elapsed()
        );
        reading.sort();
        println!("{} may read it: {reading:#?}", reading.len());
    }

    #[test]
    fn logical_paths_of_the_package_itself_are_unchanged() {
        let resolved = resolve_logical_package_path(
            Path::new("js/menu.js"),
            Path::new("target/t/menu/menu.node"),
        )
        .unwrap();
        assert_eq!(resolved, PathBuf::from("target/t/menu/menu.node"));
    }

    #[test]
    fn logical_paths_of_vendored_packages_are_remapped() {
        let resolved = resolve_logical_package_path(
            Path::new("js/@keychord/chords-menu/js/menu.js"),
            Path::new("target/t/menu/menu.node"),
        )
        .unwrap();
        assert_eq!(
            resolved,
            PathBuf::from("target/@keychord/chords-menu/target/t/menu/menu.node")
        );
    }

    #[test]
    fn logical_paths_cannot_escape_the_package() {
        assert!(resolve_logical_package_path(Path::new("js/menu.js"), Path::new("../x")).is_err());
        assert!(
            resolve_logical_package_path(Path::new("js/menu.js"), Path::new("/etc/passwd"))
                .is_err()
        );
    }
}
