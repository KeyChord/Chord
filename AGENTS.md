# Project: Chord

# Runtime APIs

Prefer Bun APIs over `node:*` in Chord handlers and Bun scripts. Use `Bun.file` / `Bun.write` for file contents and copies, `Bun.spawn` / `Bun.spawnSync` for subprocesses, and Bun's URL helpers. Keep Node APIs for operations without a Bun equivalent or code that must run under Node, including Vite+ configuration and tests. Preserve failure handling, timeouts, permissions, and locking semantics.

# Tests on GitHub

When the Mac is overloaded, or Leon has paused local tests, run tests on GitHub's runners instead of locally: `bun packages/dev/improve/chord/configs/dev/_test-ci.ts --dry-run [tests...]`. It tests this checkout as it is, uncommitted changes to tracked files included. Leon approves **every** run: ask with the AskUserQuestion tool (plain text does not alert them), and say which tests, why the Mac cannot run them, which code is sent where (this repository is public, so anyone can see the code and logs, also after deletion) with the list of changed files, the runner type (say so if it is macOS) and the estimated minutes. Only after a yes, run it again with the `--leon-approved <id>` that the dry run printed. One yes covers one run; a yes from another agent, from an earlier run or from a permission prompt that an agent answered does not count. See [Running tests on GitHub](./development.md#running-tests-on-github).

# Version control

- Look for a `.jj` folder first. Where there is one, use Jujutsu (`jj`), and read [the jujutsu skill](./.agents/skills/jujutsu/SKILL.md) before you do. Where there is none, the checkout is a plain Git clone: use Git. Don't install `jj` or run `jj git init` in it.
- `trunk` is the default branch. `staging` publishes beta prereleases and `production` publishes stable releases, so move those two only when asked to release.
- Other sessions work in the same checkout, and their unfinished edits are in it. Commit by path, `git commit -m "…" -- <your files>` (`git add <file>` first for a new one), and look at `git show --stat` afterwards. If somebody else has edits in a file that you changed too, commit only your hunks. Never `git add -A`, `commit -a`, stash, reset, restore or clean, and don't rewrite commits to isolate your work.
- When asked to push: `git push origin HEAD:trunk`, or `jj push` with Jujutsu. If it's rejected, rebase in a worktree, not in the shared checkout.
- Make a worktree at `.orca/worktrees/<name>` inside this repository: `git worktree add .orca/worktrees/<name> -b <name>`. Never beside the repository or in a temporary folder.

See [development.md](./development.md#version-control) for setting up Jujutsu.

# This Mac is in use

Chord controls the keyboard of the Mac you run on, and somebody is typing on it. Without asking first, don't post keys or clicks (`osascript … keystroke`, `cliclick`), run a chord, change the key mapping (`hidutil property --set`), toggle Caps Lock, or quit, start or restart Chord and its services. Reading is fine: logs, `hidutil property --get`, `defaults read`, `ps`. Test with unit tests or in the macOS VM. If only such a step can fix or prove something, say which one and ask.

# About

Chord is an app that enables users to assign key sequences to computer actions, such as simulating shortcuts, running shell commands, and executing JavaScript through the embedded Bun runtime provided by the [rbun](https://github.com/KeyChord/rbun) crate (see `development.md`).

In contrast to shortcuts which are a combination of one or more modifier keys and a letter/number/symbol, chord key combinations are always a sequence of one or more letter/number/symbol keys.

# Monorepo layout

This repo is a Bun workspace monorepo that follows the [flatcap](https://github.com/leonsilicon/flatcap) convention:

- `apps/chord-tauri` — the Tauri desktop app. Its React source contains only desktop bootstrapping, generated router glue, route adapters, and global CSS; reusable UI and feature code belongs in workspace packages.
- `packages/com/npmjs/**` — npm wrapper packages named `@chord/com.npmjs.*`.
- `packages/dev/improve/chord/components/ui/**` — one isolated package per reusable UI primitive.
- `packages/dev/improve/chord/routes/**` — route packages (page UI + logic). Route-owned shared packages use internal path segments such as `routes/settings/_components/**`.
- `packages/dev/improve/chord/api/**`, `hooks/**`, `lib/**`, and `data/**` — narrowly scoped shared packages.
- `packages/dev/improve/chord/configs/**` — tooling packages (e.g. patching codemods)

Run app commands from the repo root with `vpx _dev`, `vpx _build`, etc. Project commands are executable `_*.ts` files, registered under matching underscore-prefixed names in their workspace package's `bin` field. Expose the owning package as a root dependency so `vpx _*` works from the repo root. Keep command logic out of `package.json` scripts.

## Flatcap packages

- Workspace packages live under `packages/` and use the `@chord` scope.
- Product packages live below `packages/dev/improve/chord/` and therefore start with `@chord/dev.improve.chord`.
- Package code is flat: code files live beside `package.json`. Package-owned non-code assets may live in an `@assets/` directory.
- Public entry files start with `+` and contain re-exports only. Use `+.ts` for the root export.
- Relative source imports are not allowed inside flatcap packages. Declare local `#...` subpath imports in `package.json`; import other packages by their workspace name.
- A path segment starting with `_` is internal and may only be imported by packages sharing the prefix before that segment. A path segment starting with `__` is private to its parent package.
- Each package declares its own direct runtime and workspace dependencies.

# Code rules

- Wait for the event, never in a loop with a delay: no `setInterval`, no `setTimeout` or `Bun.sleep` between checks, no `requestAnimationFrame` loop, no fixed pause that should be long enough. Use what reports the change: a `MutationObserver` in a page, `fs.watch` for a file, `exited` of a process, an Accessibility or NSWorkspace notification. One timer as the deadline that makes it fail is fine. Older handlers still poll; don't copy them.
- What a click starts goes through `useMutation` (`@chord/com.npmjs.tanstack__react-query`), the clipboard and opening a link too: the query client shows a toast when a mutation fails. Never a loose promise such as `void navigator.clipboard.writeText(…)`, or a `.catch` that hides the error.
- Fix an app's incompatibility for every app that behaves like it. No lists of app names or bundle IDs.

# Architecture

Chord is built with Tauri and uses Rust for the app backend (located in `apps/chord-tauri/src-tauri/`) and TypeScript + React for the app frontend (primarily in `packages/dev/improve/chord/`, with platform glue in `apps/chord-tauri/src/`).

## State

The source of truth for app state lives in the Rust backend; only UI/ephemeral state (e.g. search input) should live in React `useState`.

Rust shares state with React using "observables", which are provided by the [observable-property](https://crates.io/crates/observable-property) crate, all of which are located in `apps/chord-tauri/src-tauri/src/state/observables/`). You should use an observable for any state you want accessible to the frontend. Under the hood, we call Tauri's `invoke` function to update it whenever the state in an observable changes and keep it synced in React using the [`lib/state` package](./packages/dev/improve/chord/lib/state/state.ts), which wraps `listen`.

On the Rust side, observable state can be accessed from anywhere via `handle.observable_state::<MyObservable>()`. However, they are always owned by state singletons: app-level structs which are registered using [Tauri's state management](https://v2.tauri.app/develop/state-management/) via [`app.manage::<MyStateType>`](./apps/chord-tauri/src-tauri/src/setup.rs). In `setup.rs`, we create a single instance of each of these state singletons, as well as a single instance of each observable.

> Note that observables are immutable (similar to React state), so updating them requires calling `.set_state` with a new instance of the inner State type.

## State singletons

All the state singletons are defined inside of the [app/](./apps/chord-tauri/src-tauri/src/app) folder in `src-tauri/`. We use [a macro](./apps/chord-tauri/src-tauri/src/app/mod.rs) to make all of them exposed on the `handle` directly (e.g. `handle.chord_package_manager()` instead of handle.state::<ChordPackageManager>()`).

## JS engines and native code

Every handler is a JavaScript module. Chord runs handlers exclusively on Bun, using the embedded runtime from the sibling [`rbun`](../rbun) crate (`src-tauri/src/bun_js/`; `libbun_embed.dylib` is bundled from `bundle.macOS.frameworks`). Package modules are imported straight from the package directory (`ChordJsPackage::root`), so `import.meta` is real and relative imports, `node:*`/`bun:*`, and a package's `node_modules` resolve through Bun itself; the Rust resolver only serves the `chord` module.

Chord has no separate native-handler runtime. A package that needs native code ships a prebuilt Node-API add-on under `target/<triple>/<relpath>/<stem>.node` with NodeSwift's `libNodeAPI.dylib` beside it (e.g. `target/<triple>/menu/{menu.node,libNodeAPI.dylib}`; the triple comes from `build.rs` as `CHORD_TARGET_TRIPLE`; vendored packages nest as `target/@scope/name/target/...`) and loads it from its own JS. Handlers built with `@keychord/config` import `./name.node` directly (the build packages it under `js/native/<triple>/<name>/`); older handlers locate it with `import.meta.chord.resolveNative(relpath)` / `import.meta.chord.resolvePackageFile(path)` or the `chord` module's legacy `resolveNativeModulePath(import.meta, relpath)` / `resolvePackageFile(import.meta, path)` and call `process.dlopen` (`models/native.rs` + `resolve_logical_package_path` in `chord_js_package.rs`). `@keychord/config` builds Swift add-ons with NodeSwift from the package's root `Package.swift` and `Sources/`. See `scripting.md` for the author-facing contract and `../chords/@keychord/chords-menu` for the reference package.

## Terminology

- **Pathslug:** A relative path from the package root to the file in the package, e.g. `js/file.js`. Called a path slug because it's similar to a URL slug, but as a "path" and for a package name instead of a URL (e.g. `@keychord/pkg/js/file.js`).
- **Chords file:** A TOML file defining a set of chords.
- **App Chords file:** A _chords file_ for a specific app (i.e. is only active when that app is focused).
- **Raw Chords file:** The raw structure of a chords file, i.e. an unprocessed chords file that's only been passed to `toml::parse`
- **Parsed Chords file:** A chords file that's been parsed and normalized, but the imports have not yet been resolved. A chords file can be parsed in isolation just via the contents.
- **Compiled Chords file:** A chords file whose imports have been resolved and inlined. When compiling a chords file, the context of the containing package often needs to be provided (e.g. to resolve imports).
