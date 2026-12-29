# Development

> [!NOTE]
> This document is largely AI-written, so parts of it may not be fully accurate. It will be replaced with a hand-written version when I get the time.

This guide is for building _Chord_ from source. To just use it, download the app as described in the [readme](./readme.md#installation).

## Building from source

_Chord_ builds on macOS. It links against a patched Bun from [rbun](https://github.com/KeyChord/rbun), which has to be checked out next to this repo, with its Bun submodule:

```sh
mkdir KeyChord && cd KeyChord
git clone https://github.com/KeyChord/Chord
git clone --recurse-submodules https://github.com/KeyChord/rbun
```

[KeyChord/chords](https://github.com/KeyChord/chords) is optional. When it is checked out next to `Chord`, development builds read Chord's core `0` bindings from it (see [Editing an installed package locally](#editing-an-installed-package-locally)).

Then install the toolchain (see [Toolchain](#toolchain)), build Bun once, and start the app:

```sh
cd Chord
proto install
bun install --frozen-lockfile
# one-time: build Bun and libbun_embed.dylib in the rbun checkout (~20 min cold);
# install the prerequisites from rbun's README first
(cd ../rbun && bun install && bun run _build-bun)
vpx _dev
```

`vpx _dev` signs the development app with a certificate-backed code-signing identity and does not fall back to ad-hoc signing. If you are not on the maintainer's machine, set `CHORD_DEV_SIGNING_IDENTITY` to one of your identities (list them with `security find-identity -v -p codesigning`; a free Apple Development certificate from Xcode works). The development app is called **Chord (Development)** and needs its own Accessibility grant.

Use `vpx _dev --force` to restart an existing development
session. The launcher quits mprocs through its loopback control server on port 1422
and frees the Vite port 1420 before starting the stack. Without
`--force`, occupied ports are reported and the existing session is left running.

## Testing your changes while using Chord

To try your changes in everyday use, without keeping a development server running, install a
development build next to Chord:

```sh
git clone https://github.com/KeyChord/Chord
./Chord/setup-dev.sh
```

`setup-dev.sh` installs the Command Line Tools, rustup, proto, the pinned Bun and Rust, and the
dependencies. It then runs `vpx _setup-dev`, which:

- clones [rbun](https://github.com/KeyChord/rbun) next to the repository at the commit releases
  build against, unless it is already there;
- downloads the prebuilt Bun runtime that rbun checkout names into `~/.cache/rbun/`, unless the rbun
  checkout has its own build. You don't need to build Bun or install its Homebrew packages;
- picks a signing identity: `CHORD_DEV_SIGNING_IDENTITY`, the one `tauri.conf.json` names, or any
  Apple Development identity. Without one it creates a self-signed certificate in a keychain of its
  own, under `~/Library/Application Support/com.leonsilicon.chord.development/local-signing/`. Every
  build it signs shares one designated requirement, so the Accessibility grant survives rebuilds;
- builds `Chord (Development)` with the frontend built in, signs it, checks that it loads no code
  from outside itself, installs it in `~/Applications` and opens it.

The first time, follow the steps that **Chord (Development)** shows to allow it in System Settings.
While it runs it owns the keyboard and the installed Chord waits on standby; quit it
to switch back (see [Input ownership across app instances](#input-ownership-across-app-instances)).
It has its own settings and package approvals. After changing the code, run `vpx _setup-dev` again:
it rebuilds incrementally and the new app replaces the running one.

Every step checks before acting, so running setup again is always safe. `--check` reports each step
and changes nothing, and `--json` prints one event per line. See the
[package README](packages/dev/improve/chord/configs/dev/setup/README.md) for the other options. The
build keeps debug assertions, which turn the updater off so a release can't replace it.
`--optimized` builds with optimizations: it is slower to build and faster to use.

## Version control

Chord uses Jujutsu (`jj`) in a colocated Git checkout, following Haniverse's
workflow with `trunk` as the integration bookmark. Existing Git history and remotes
are reused. Install `jj` on macOS with `brew install jj`, then initialize each new
checkout from the repository root:

```sh
jj git init --colocate
jj config edit --repo
```

Add the following repository-local configuration. It overrides Haniverse's
user-level `trunk` aliases only for Chord; user identity and other user settings
are inherited.

```toml
[revset-aliases]
'trunk()' = 'trunk@origin'

[aliases]
gf = ["git", "fetch"]
pull = ["util", "exec", "--", "bash", "-c", """
set -e
jj git fetch
jj bookmark set trunk -r trunk@origin --allow-backwards
jj rebase -d trunk
"""]
push = ["util", "exec", "--", "bash", "-c", """
set -e
target=$(jj log --no-graph -r 'heads(::@ & mutable() & ~description(exact:"") & ~empty())' -T 'commit_id' 2>/dev/null || true)
if [ -z "$target" ]; then
  echo "error: nothing to push (no described, non-empty commit on this branch)" >&2
  exit 1
fi
jj bookmark move trunk --to "$target"
exec jj git push -b trunk "$@"
""", "bash"]
```

Track the integration bookmark once:

```sh
jj bookmark track trunk --remote origin
```

Everyday commands:

```sh
jj st
jj --no-pager diff --git
jj --no-pager log
jj describe -m "Describe the change"
jj push       # advance trunk to the latest described, non-empty change and push
jj pull       # fetch origin, update trunk, and rebase onto it
```

Changes are snapshotted automatically; there is no staging area. `jj push` skips
empty or undescribed changes and forwards options such as `--dry-run` to
`jj git push`. `jj pull` rebases the working copy, so run it when shared work is
ready to move. The agent workflow is documented in
[the jujutsu skill](./.agents/skills/jujutsu/SKILL.md).

## Frontend components

Chord uses [HeroUI v3](https://heroui.com/docs/react/getting-started/quick-start).
Shared adapters in `packages/dev/improve/chord/components/ui/` provide compact
desktop sizing and compose HeroUI's accessible controls. Each adapter declares
its own `@heroui/react` dependency; feature packages import the Chord adapter.
The CodeMirror editor and app-specific layouts remain custom components.

`apps/chord-tauri/src/global.css` imports HeroUI's theme and only the component
styles Chord uses. Add the matching `@heroui/styles/components/<name>.css` import
when introducing another HeroUI primitive. Keep the body and root transparent
for the native chord overlay. Settings surfaces define their own backgrounds.

### Previewing pages in Storybook

`vpx _storybook` serves every Settings page, onboarding and the Hint Panel at
http://127.0.0.1:6006 without starting Chord, so it never takes over Caps Lock
or competes with a running copy. `vpx _storybook build` writes a static copy to
`apps/chord-tauri/storybook-static/`. Both run under Bun.

Storybook builds with the app's own `vite.config.ts`. Each story is one of the
app's real routes, rendered against a stand-in backend in
`apps/chord-tauri/stories/backend/`. That stand-in answers every TauRPC
procedure through Tauri's `mockIPC`, and publishes state changes as `state:<id>`
events, so switches and other controls update as they do in the app. Each call
appears in the Actions panel. A story changes the starting state, or how a
procedure answers, through `parameters`:

```tsx
export const UpdateAvailable: Story = {
	args: { path: '/settings/general' },
	parameters: backend({
		states: { 'app-update': { status: 'available', update: { version: '0.5.0' } } },
		procedures: { getOnboardingInfo: () => ({ needsMoveToApplications: true, accessibilityPaneName: 'Privacy & Security', mustBeAddedByHand: false }) },
	}),
};
```

`states` replaces fields of the defaults in `states.ts`, one level deep.
Sample packages are in `chords.ts`, written the way a chords file writes them.
Use the toolbar to switch between Light and Dark, and between the Settings
window's normal and smallest sizes. Native surfaces are not part of the page,
so they don't appear: the tray icon, the frosted glass and the window sizing.

## Toolchain

Chord uses [proto](https://moonrepo.dev/proto) to install the versions of Bun and Rust pinned for the repository.
Install [Vite+](https://viteplus.dev/guide) as well to make `vpx` available.

Install proto on macOS, Linux, or WSL:

```sh
bash <(curl -fsSL https://moonrepo.dev/install/proto.sh) 0.61.1 --yes
```

Restart your shell, then install the toolchain and project dependencies from the repository root:

```sh
proto install
bun install --frozen-lockfile
```

Project commands are executable `_*.ts` files exposed as workspace binaries. Run them
from the repository root with `vpx`; Bun remains their runtime through the shebang.

```sh
vpx _dev                       # desktop development session
vpx _build                     # type-check and build the frontend
vpx _release-macos             # package the production macOS app
vpx _lint                      # lint and apply fixes
vpx _gen-types                 # regenerate Rust model types
vpx _e2e-macos test --build     # build and test the production app in Tart
vpx _e2e-macos journey --build  # go from the website to a first chord, as a new user, in Tart
```

`vpx _vite-dev`, `vpx _preview`, and `vpx _tauri` expose the underlying app tools.
`vpx _tauri-dev` starts the signed development launcher directly. Tauri build hooks
invoke the same `_*.ts` files with Bun, so CI does not require a global Vite+ install.

Start the desktop app with `vpx _dev`, after building rbun's Bun once as shown in
[Building from source](#building-from-source).

On Linux and Windows, install the native [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/). Check out `KeyChord/rbun` beside this repository so Cargo can resolve the macOS dependency. Stage the installed Bun executable before starting Tauri:

```sh
bun apps/chord-tauri/_stage-bun.ts
vpx _dev
```

Linux builds also require the ALSA development package (`libasound2-dev` on Debian and Ubuntu), and `vpx _dev` needs `lsof` on Linux. The Linux desktop backend needs an X11 session and keyboard device access. Follow the [Linux setup instructions](readme.md#linux-and-windows). Windows uses the Microsoft Rust target and WebView2.

On macOS, the development runner builds with Tauri and uses Cargo's runner hook
to launch a signed, immutable `.app` snapshot through Launch Services. The executable
and embedded Bun dylib are copied out of the build directories; the copy's Bun
load command points directly to its bundled dylib. Rebuilding Chord or rbun while
the app is running cannot replace these files. Vite hot reload still works.
These commands also resolve inside `apps/chord-tauri`; the launchers select their own working directory.
Raw `cargo run` or `tauri dev` bypasses this launcher and runs the build output directly.

Snapshots live in `~/Library/Application Support/<development identifier>/runtime-snapshots/`,
outside Cargo's target directory. `current` is updated atomically after signing and
verification; CLI installation points through it so CLI links survive rebuilds.
Every app and CLI worker holds a shared runtime lease. Collection removes only
non-current snapshots whose lease can be acquired exclusively. Do not manually
remove a snapshot while it is in use. The runner forwards stop signals to the
specific launched app after verifying its PID's executable path.

The default signing identity comes from `bundle.macOS.signingIdentity`; override it
with `CHORD_DEV_SIGNING_IDENTITY` or `APPLE_SIGNING_IDENTITY`. A certificate-backed
identity is required; the launcher does not fall back to ad-hoc signing. Grant
Accessibility to **Chord (Development)** once after switching to this launcher.
Warp's grants no longer authorize the app. Chord continues to stop interception
whenever access is unavailable and resumes after a grant. Permission logs report
executable replacement separately, rather than claiming every failed check was a
revocation.

Chord needs only Accessibility. Its event tap is an active filter, which macOS
authorizes through Accessibility, and nothing reads raw HID input. macOS also
reports Input Monitoring as granted to an app that only has Accessibility.

Verify the snapshot launcher on a Mac with the configured signing certificate and
an active desktop session using
`bun test ./packages/dev/improve/chord/configs/dev/tauri/runtime.test.ts`.
The tests exercise signed executable/library isolation, generation leases,
PID-safe signaling, and Launch Services output/shutdown. Rust's runtime-worker
lease and permission-state tests are included in `cargo test --lib`.

Compare isolated package workers with the previous in-process Bun runtime using
`bun apps/chord-tauri/src-tauri/tests/package-isolation/benchmark.ts` from the root.
It builds optimized binaries and records paired latency, throughput, startup, and
resource measurements. See [the benchmark guide](./apps/chord-tauri/src-tauri/tests/package-isolation/README.md#performance-comparison)
for cases, options, and interpretation.

On macOS, a new development app launch replaces the running instance with the
same development bundle identifier. Startup logs the previous PID, sends SIGTERM,
and waits for it to exit before starting the new instance. If it ignores SIGTERM
for two seconds, startup verifies its socket ownership and sends SIGKILL. Concurrent launches
are serialized. CLI chord commands still forward to the running app, and
production/beta launches retain the existing instance.

### Rust builds

[mbx](https://mr-boxington.jdx.dev) caches Rust builds across every checkout on a machine. Install it
(`cargo install mbx --locked` or its release archive), run `mbx setup` once, and put its shim directory
(`~/Library/Application Support/mbx/bin` on macOS) first on `PATH`. Every `cargo` then goes through it,
including the ones Tauri and the scripts here start. A new checkout restores its dependencies instead of
compiling them, `target` becomes a link to a folder that mbx cleans up by size and age, and all builds
share one CPU and memory budget. Chord builds the same without it.

- `src-tauri/.mbx.toml` holds this repository's settings. Debug info and panic locations name the
  workspace root `${workspace}`; set `MBX_SHARE_WORKSPACE_ROOT=0` for real paths.
- Don't set a compiler wrapper (`RUSTC_WRAPPER`, `build.rustc-wrapper`) or use Cranelift. Either turns
  mbx's Rust caching off.
- `MBX_SUMMARY=full` reports what a build reused, and `mbx explain --last` why something missed.
- A build with nothing changed should compile nothing. If Chord compiles again, `cargo build -v` names
  the cause. The usual one is a `rerun-if-changed` path that doesn't exist: Cargo doesn't expand
  wildcards, and it treats a missing path as changed on every build.

### Input ownership across app instances

Each process registers at most one keyboard event tap.
All app channels share an OS-held input lease. Development bundle identifiers
(`com.leonsilicon.chord.development` and its dotted suffixes) take priority over
production and other channels. Among instances of the same priority, the current
owner stays active until it exits or becomes ineligible.

An instance must have Accessibility enabled and its event tap running before
requesting ownership. Standby instances forward keyboard
events untouched and leave the Caps key to macOS. On handoff, Chord drains in-flight
input processing, exits chord mode, clears held-key state, and rejects queued
input from the previous ownership generation. Ownership is checked every 250 ms;
a handoff also waits for any current input handler to finish.

Lease files live in the user's application-support directory under
`com.leonsilicon.chord/input-ownership-v1/`, shared across bundle identifiers and
independent of `TMPDIR`. **Do not delete these files while Chord is running.**
Their existence does not indicate ownership: the OS releases the locks even on
crash or force-quit, so a remaining lockfile cannot suppress another instance.
Ownership transitions appear in logs as `Input ownership: active` / `standby`.

Both dev and production must run a build containing this protocol. Older installed
builds do not participate and must be quit or updated before running alongside dev.

### Caps key ownership

The input listener samples the configured Leader on the initial Push down and queues
that decision with the key event. A later Leader press or an auto-repeat cannot
start a chord. Every binding has a Leader. The Instant Mode key pressed with the
Leader held starts a chord too, in Instant Mode, and then stands in for Push until
it comes up (`tests/instant-mode/README.md`). The chord keeps the bindings it started with until it ends, even if Settings changes
in the meantime.

macOS toggles Caps Lock in its HID filter, separately from the event stream that
Chord's tap sees, so the two cannot be ordered. When a binding uses Caps Lock, the input owner remaps
the physical Caps key (usage `0x700000039`) to F20 (`0x70000006F`) in the
system-wide `UserKeyMapping` (`app/keyboard/caps_remap.rs`). macOS then never
toggles Caps Lock on its own. The key reaches the tap as F20, in order with Space,
and the tap swallows it. Chord is the only writer of the toggle
(`IOHIDSetModifierLockState`); `caps_lock_guard.rs` holds the rules. Chord edits
only its own entry. Other Caps entries it displaces are restored when it lets go,
unless the Caps key has been mapped again since.

The mapping outlives the process that set it. Taking ownership records the holder
(PID and start time) and the displaced entries in
`com.leonsilicon.chord/caps-remap-v1/state.json` in the application-support
directory, shared across channels and guarded by `state.lock`. Giving up ownership
or quitting removes the entry and the file. For crashes, Chord registers a launchd
agent (`~/Library/LaunchAgents/<identifier>.caps-guardian.plist`; development
variants share `com.leonsilicon.chord.development.caps-guardian`). It runs
`chord __caps-guardian --state <file>` and is kept alive exactly while the state
file exists, including at the next login. The guardian waits on the holder's exit
and on the state directory with kqueue, removes a dead holder's mapping, and exits
when the file is gone. launchd throttles respawns to one every 10 seconds, so the
guardian can start up to 10 seconds late after a quick relaunch. Its log is
`<label>.log` next to the state file. A development launch re-registers the agent
when the executable path changes.

For a held activation, Caps as Leader arms when pressed with Caps Lock off. With
Caps Lock on, pressing Caps turns it off so someone typing in capitals can end the
word with a space. The tap reads the lock state from the flags of the press. Timed
activation can also use that press and restores the prior lock state when Chord ends.

Secure Input hides key presses from every event tap, and a password field, Terminal's
Secure Keyboard Entry, or an app that forgot to turn it off can have it on for hours.
The owner therefore also registers a Carbon hotkey for F20 (`caps_hotkey.rs`), which
macOS still delivers. It only fires while the tap cannot see the key; the tap swallows
it otherwise. That makes it a witness too: a Caps event that reaches the hotkey while
Secure Input is off means the tap has stopped receiving events, and the tap is
replaced.

With the default binding, while such a blind Caps press is held, Space is registered as a hotkey as well, so
Caps+Space still starts Chord. macOS delivers hotkeys under Secure Input only for keys
that type nothing, so the rest of the chord cannot arrive that way. For that chord, an
invisible window of Chord's own takes the key focus without activating Chord
(`key_catcher.rs`) and reads the keys as ordinary key events; the app in front stays
in front and gets the keyboard back when the chord ends. The keys Chord simulates
meanwhile land in that window and are passed on to the app in front. The Hint Panel is
a separate window and never takes the keyboard. A Space press the hotkey swallowed
that turns out not to be Chord's is posted back to the app.

Custom bindings normally require the event tap. A single Caps Lock Push can also
arrive through its Carbon hotkey. With a custom Leader, the hotkey cannot confirm
that Leader is still held, so Chord waits until the tap sees the keys again.

Registering Space takes about half a millisecond after Caps goes down, so under Secure
Input a Space that arrives sooner is typed. Fingers are never that fast one after the
other, but a keyboard reports its keys in slices (8 ms on a MacBook), and two keys
pressed within one slice arrive together. To know how close real presses come,
`caps_space_gap.rs` measures the gap on every activation, from the events' own
timestamps, and logs a new shortest gap and a summary every 50 activations and on
quit (`Caps+Space: Space followed Caps by …`).

A Caps Lock toggle from macOS (keycode 57 in the session tap) can mean another app
removed the mapping. Chord checks the mapping and reinstalls it when needed. UTM's
"Caps Lock as key" mode can remove it on launch.

When Caps Lock is the Leader, Automatic mode can use an explicit Caps Lock toggle
as the first event of a timed activation. The next unmodified press must be the
configured Push key from the same event source and fall within the window. Timed
mode also accepts a physical Caps tap. Hold mode uses the physical press and release.

Apps learn about Caps Lock changes from `flagsChanged` events. A real toggle sends
one with keycode 57. `IOHIDSetModifierLockState` instead sends one with keycode 255
from every keyboard, then another with the next key's code just before that key.
Chromium ignores these and Safari reports an "Unidentified" key. While Chord owns
input, the tap rewrites the first report of each change (a `flagsChanged` event in
which only the Caps Lock flag changed) to keycode 57, and swallows the repeats. Every
app then sees what a real toggle would send, whichever app changed the state.

VoiceOver only recognizes the physical Caps key as its modifier. Chord behaves the
same for VoiceOver users. When VoiceOver has been set up with Caps Lock as a
possible modifier (`SCRKeysToUseForVOModifier` in `com.apple.VoiceOver4/default` is
not 0), the Activation Trigger settings card recommends Control-Option instead
(`app/keyboard/voice_over.rs`).

To check the mapping by hand, read `UserKeyMapping` from an
`IOHIDEventSystemClient` with no service. `hidutil property --get UserKeyMapping`
lists each keyboard's copy instead.

### Runtime log levels

While the development runner is open, focus the `tauri` pane and enter a log command:

```text
log debug
log info
log trace
log toggle
log status
```

Level changes take effect immediately and are persisted as `logLevel` in the development app's
state store. `RUST_LOG` remains a startup override and takes precedence over the persisted level.

After changing IPC methods, regenerate the frontend bindings without launching
the app with `cargo test --manifest-path apps/chord-tauri/src-tauri/Cargo.toml --lib export_typescript_bindings -- --ignored`.
Run `vpx _gen-types` after changing observable or model types.

The project tool versions are declared in [`.prototools`](./.prototools). Rust is also pinned in [`rust-toolchain.toml`](./rust-toolchain.toml) because proto delegates Rust version selection to rustup.

## File-picker chord context

Native macOS Open/Save panels temporarily give `com.apple.finder` chords priority
over the foreground app's chords, followed by global chords. The real app ID is
preserved for handlers and shortcut delivery, and the Hint Panel shows the same
Finder bindings. The Finder package must be installed or linked into `~/.chord/packages`.

An Accessibility observer listens for window/sheet creation, focus changes and
destruction. Workspace activation/lifecycle notifications maintain observers for
the foreground app and Open/Save panel services. macOS sends no launch notification
for those services, so key-value observing of `NSWorkspace.runningApplications` keeps
their PIDs; all running apps are scanned only at start, on wake and after an unclear
change. Debug builds also scan on every refresh and warn if the two differ. Each
event refreshes cached context; keyboard dispatch reads that cache without querying
Accessibility or running a polling timer. Initial attachment also recognizes an already-open panel.
Revoking Accessibility access releases the observers and clears the context;
granting it attaches them again.

The listener lives in `app/frontmost/file_picker/native.rs`, using `objc2`
framework bindings. The Caps key mapping and toggle state live in
`app/keyboard/caps_remap.rs` and `caps_lock.rs`. These components and their
fixtures are Rust; Chord no longer compiles handwritten C or Objective-C sources.

Detection uses AppKit's nonlocalized `open-panel` / `save-panel` identifiers on
the focused picker or its containing sheet, so ordinary alerts do not activate
Finder chords. Custom file browsers without those identifiers are not recognized.
Finder bindings that explicitly launch or script Finder retain that behavior.

See the [native fixture](apps/chord-tauri/src-tauri/tests/file-picker/README.md)
for listener validation, `cargo test --lib file_picker_tests` for scope tests and
`cargo test --lib file_picker::native` for the panel services' PIDs.

## Editing an installed package locally

Chord's core `0` bindings live in the sibling checkout at
`../chords/@keychord/chords-chord/chords/com/leonsilicon/chord/macos.toml`.
Development builds mount that file into the package store and read it through that link. Keep its distribution copy
at `apps/chord-tauri/data/chords-chord/chords/com/leonsilicon/chord/macos.toml`
in sync; builds without the sibling checkout embed that copy. The core file is
always loaded globally and cannot be disabled or replaced by another package source.

To run a local checkout instead of an installed package, link it into `~/.chord/packages`:

```sh
ln -s ~/Developer/github/KeyChord/chords/@keychord/chords-menu ~/.chord/packages/chords-menu
```

Folders in `~/.chord/packages` load after every other source, so a package there replaces an
installed package with the same `package.json` name. Link a whole package monorepo the same way
(see [Package monorepos](#package-monorepos)). Approve the linked packages in Settings → Chords,
then reload with `0,r` (or the tray reload action) after editing chords or JavaScript. Removing
the link restores the installed version without changing your local files.

All runtime package reads, including manifests, chords, JavaScript and native-file
resolution, start in `~/.chord/packages`. The layout is:

- `@keychord/` is the trusted official namespace. Verified official downloads are
  mounted below `@keychord/.managed/<source-id>/<original-folder-name>`; this keeps
  revisions distinct while retaining the backing checkouts below `.sources/`.
- Other visible folders (including manually added symlinks and scoped packages)
  require approval in Chords → Packages, where they are listed with the other packages
  as awaiting approval, before their chords or handlers load. Chord approves packages it creates through Local Chords, including
  a newly created default package. Existing folders are never approved implicitly.
- `.sources/github.com/<owner>/<repo>/<full-commit>/` contains downloaded checkouts.
  GitHub names are case-insensitive. Different owners, repositories and commits
  have separate paths; syncing or resetting never overwrites another revision.
- `.linked/<source-id>/<original-folder-name>` mounts local folders.
  The source ID uses the complete canonical checkout path, so equal folder names
  in different locations remain distinct. Editing the original checkout works as before.
- `.core` contains the protected core bindings, scoped by build contents and,
  for development, source checkout.

The source stores still select active repositories; retained downloads and old
revisions are not automatically activated. At startup, existing downloaded checkouts
move from the app cache into this store, preserving pinned revisions.
There is no fallback loader outside `~/.chord/packages`.

Approvals live in the app's `package-trust.json` store, outside package contents,
and include both the logical package path and its canonical target. A manifest's
name does not confer trust; changing a linked package's target requires approval
again. Revoke Approval removes its chords and runtime registrations immediately,
even if a subsequent reload fails. Local overrides of official repositories also
require approval. New third-party packages must be downloaded and extracted
manually; **Add to Chord** links accept official repositories only.

## Package monorepos

A folder in `~/.chord/packages` that is not a package itself (no `package.json`, `chords/`,
`js/` or `bin/`) but holds `chords-*` packages adds each of them, usually through a link to a
monorepo checkout:

```sh
ln -s ~/Developer/github/KeyChord/chords ~/.chord/packages/chords-development
```

Chord discovers `chords-*` folders directly below the root or nested in other folders; no
`packages/` directory is required. Each matching folder is its own package, named by its
`package.json` name or, when absent, its folder name. A matching folder must contain
`package.json` or a `chords/`, `js/`, or `bin/` directory; empty folders and leftover build
folders are ignored. Discovery stops at each package and skips hidden directories (including
`.git`, `.jj`, `.moon`, and `.build`), `node_modules`, and `target`, so vendored dependencies
and build outputs are not treated as separate packages. When two of them share a name, the
first by path loads.

The packages appear in Settings → Chords → Packages, each awaiting approval like any other
folder in `~/.chord/packages`; approving one is what enables it, and **Approve all** reviews
every waiting package at once. Chord's core `0` bindings stay protected whichever folder
provides `@keychord/chords-chord`. A reload
rescans the monorepo, including new or removed packages.

Packages with the same name are overridden in this order (last wins): default config
packages, GitHub sources, local folders, and the folders in `~/.chord/packages` (including
monorepos linked there). Repo slugs and paths are sorted within each group for consistent
results.

## Browse catalog

The **Browse Chords** button in Settings → Chords opens [the package catalog](https://trychord.app/packages).
The website discovers packages in the public `KeyChord/chords` repository and links to
their individual GitHub mirrors. **Add to Chord** opens the app and asks for confirmation
before installing a mirror. Manage installed packages and their sources in Settings → Chords.

## Stores

There can be many owners of Observables (e.g. the AppHandle needs to `.manage` it so we can read the current state when initializing a window, and certain structs should be able to own it in order to modify it).

## JavaScript runtime

Chord runs all JS handlers on Bun, embedded through the
[`rbun`](https://github.com/KeyChord/rbun) crate checked out next to this repo
at `../rbun`. Packages can use Bun and Node APIs and load native code through
Node-API add-ons with `process.dlopen`. The build links `libbun_embed.dylib`
from the rbun checkout, so build it once:

```sh
# one-time: build Bun and libbun_embed.dylib in the rbun checkout (~20 min cold);
# install the prerequisites from rbun's README first
(cd ../rbun && bun install && bun run _build-bun)

vpx _dev
```

The runtime integration lives in `apps/chord-tauri/src-tauri/src/bun_js/` and exposes the
`chord` module to packages. The desktop app supervises one child process per
installed JavaScript package; it never executes package JavaScript or loads
package native add-ons in the GUI process. The hidden `__package-worker` CLI
command owns each persistent VM and its native UI event loop. State and keyboard
host APIs use authenticated, bounded IPC. A stable supervisor replaces crashed
workers and restores handler factories in registration order without configuration
reload. Handler IDs remain valid; failed actions are not replayed. Repeated failures
use exponential backoff from 250 ms to 30 seconds, resetting after a healthy minute. See the
[isolation regression](apps/chord-tauri/src-tauri/tests/package-isolation/README.md).

The first load after launch publishes the packages before their handlers have registered, so
shortcuts and shell commands don't wait for the workers. A package that is still registering
(`ChordPackage::loading`) already takes its place in matching, so no lower-ranked chord runs in
its stead: a chord that needs its JavaScript says that it is still loading. When a package holds
the others up, those that have finished are published without it. Later reloads keep the old
packages in use until all the new ones are ready.

The CLI uses the same embedded runtime:

```sh
apps/chord-tauri/src-tauri/target/debug/chord bun ./script.ts
apps/chord-tauri/src-tauri/target/debug/chord run ./script.ts export-name arg1 arg2
```

## Running tests on GitHub

When the Mac is too busy to test, [`test-ci.yaml`](.github/workflows/test-ci.yaml) runs tests on GitHub's standard
runners. They are free, because this repository is public. The command needs only Bun and a signed-in `gh`, and
works from any checkout or worktree, without installed dependencies:

```sh
bun packages/dev/improve/chord/configs/dev/_test-ci.ts --dry-run                           # all suites
bun packages/dev/improve/chord/configs/dev/_test-ci.ts --dry-run --suite rust              # one suite
bun packages/dev/improve/chord/configs/dev/_test-ci.ts --dry-run --suite rust json_store   # tests by name
bun packages/dev/improve/chord/configs/dev/_test-ci.ts --dry-run packages/dev/improve/chord/lib/state/drafts.test.tsx
```

- `bun`: the TypeScript tests, on Linux. Tests that need macOS are skipped.
- `bun-macos`: the TypeScript tests on macOS.
- `instant-mode`: the portable Rust tests of Instant Mode, on Linux.
- `rust`: `cargo test --lib` of the app, on macOS. It links the published Bun library of the rbun commit that
  `release.yaml` pins, not a local rbun checkout.

It sends the tracked files as they are on disk, unpushed commits and uncommitted changes included, as one commit on a
temporary branch `test-ci/<id>`, and deletes the branch after the run. It leaves the working copy, index, stash and
branch alone. Ignored files are never sent. Untracked files are listed and left out; `--add <path>` sends one. It
sends nothing if a changed file looks like it has a secret in it. It then waits, prints the failed tests with their
messages and the link, and exits with an error unless every chosen suite ran and passed. After `--timeout` minutes
(60 by default) or Ctrl-C it cancels the run. If it is killed outright, delete the branch by hand.

**Everything it sends is public.** Anyone can see the code and the logs, and may keep them after the branch is gone.

Leon approves every run. `--dry-run` sends nothing, and prints what would be sent and an approval ID. The command only
starts with `--leon-approved <id>`, and refuses an ID that is for other code or tests, or that was used before. This is
a reminder, not a lock: an agent that has Leon's GitHub login can pass the flag, or start the workflow, without asking.

It cannot run the [end-to-end tests](#end-to-end-tests) (`*.e2e.ts` and `journey`), which need Tart virtual machines:
GitHub's macOS runners are virtual machines themselves and cannot start others. The checks under
`src-tauri/tests` that need a signed app, a permission or a person also stay local, as do tests of Linux- and
Windows-only code.

The workflow always runs as it is on `trunk`, so changes to it count only once they are there. A failed run therefore
shows up as a failed check on the latest commit of `trunk`, though it tested other code.

## End-to-end tests

End-to-end tests run the production app in a macOS virtual machine, so they can type real
keystrokes, remap the Caps key, and crash Chord without touching the host. They live in
`packages/dev/improve/chord/configs/e2e/macos` as `*.e2e.ts` files, which a plain `bun test`
does not pick up. They need [tart](https://tart.run) on an Apple Silicon Mac (`TART` may point
to its binary).

```sh
vpx _e2e-macos setup          # once: builds the golden VM (downloads about 30 GB)
vpx _e2e-macos setup --concurrency 2  # fewer parallel downloads on a shared connection
vpx _e2e-macos test --build   # builds the DMG as the release workflow does, then tests it
vpx _e2e-macos test           # tests the newest DMG under apps/chord-tauri/src-tauri/target
vpx _e2e-macos test --release v0.4.8  # tests a published release
```

`--build` produces the signed release app and DMG, with updater archives disabled so a
`TAURI_SIGNING_PRIVATE_KEY` is not needed. Image download progress is printed during setup.
Download concurrency defaults to 4. A completed image pull is cached, and subsequent test
runs clone the local `chord-e2e-golden` VM without downloading the image again. `setup --force`
rebuilds the golden VM; the existing golden VM is replaced only after provisioning succeeds.
The CLI also finds `tart.app` in `~/Applications` or `/Applications` when it is not on `PATH`.

`setup` clones Cirrus Labs' macOS 27 vanilla image (auto-login, SSH and passwordless sudo for
`admin`/`admin`) and disables System Integrity Protection in Recovery by typing `csrutil disable`
over VNC; screenshots of each step land in `target/e2e/setup/`. With SIP off, a test run can
grant Accessibility by writing the system TCC database, pinned to the app's designated code
requirement, as if the user had switched it on in System Settings.

Each `test` run clones the golden VM, installs the DMG by mounting it and copying the app to
`/Applications`, and runs the tests against it. Tests drive the VM through two channels: SSH
for setup and assertions, and Virtualization.framework's VNC server (`tart run
--vnc-experimental`) for input. VNC key events arrive on the VM's virtual keyboard, so they pass
through `UserKeyMapping` and reach Chord's event tap like presses on a physical keyboard. A
failed test saves a screenshot and Chord's log to `target/e2e/runs/<run>/`. The clone is deleted
afterwards unless `--keep` is passed.

To iterate on tests, keep a VM running and rerun against it; each run reinstalls the DMG:

```sh
vpx _e2e-macos up                          # boots a clone with Chord installed and running
vpx _e2e-macos test --vm <name> [files...]
vpx _e2e-macos ssh                         # or: vpx _e2e-macos screenshot
vpx _e2e-macos down
```

`up` and `test` print a `vnc://` URL; `open` it to watch or control the VM in Screen Sharing.
Tests use `Session` from `#session`: `session.chord("/er")` holds Space, types the keys, and
releases Space (or presses Caps with `{ complete: "caps" }`); `session.restartChord({ name:
files })` replaces personal packages in `~/.chord/packages` and waits until they are loaded; and
`session.openRecorder(file)` opens a Terminal window that records the keystrokes it receives.
Fixture setup preserves the managed package directories and the default package, and records
approval for each test package's exact path and canonical target before launching Chord.

The tests cover shell and Bun handlers, completion by Space release and by Caps,
swallowing chord input before it reaches the focused app, Caps remapping and toggling, the
rule that Caps+Space needs Caps Lock off, crash recovery through the Caps guardian, and remap
cleanup on quit. `secure-input.e2e.ts` repeats the chord tests under Secure Input, held once
by the app in front (Terminal's Secure Keyboard Entry) and once by a background app that
never lets go (`secure-input-holder.swift`, compiled on the host). The VNC protocol unit tests
run separately with `bun test packages/dev/improve/chord/configs/e2e/macos/vnc.test.ts`.

### The first run, from zero

`journey` goes through everything a new user does, with nothing installed beforehand: visit the
website, download Chord through Safari, drag it out of the disk image, follow the setup in the
app, make a first chord, and use it.

```sh
vpx _e2e-macos journey --build     # a build from this checkout, through a local copy of the site
vpx _e2e-macos journey --site http://localhost:8787 --build  # also an unpublished website
vpx _e2e-macos journey --published # exactly what a new user gets today from trychord.app
vpx _e2e-macos journey --published --intel  # the same through the Intel link, under Rosetta
```

The run leaves `target/e2e/runs/<run>/journey.md`: each step with a screenshot and how long it
took. To see it live, `open` the `vnc://` URL it prints.

VMs reach the internet through the host's NAT, which stops working while the host is on a full-tunnel
VPN (`0/1` and `128.0/1` through a `utun` in `netstat -rn -f inet`). A journey then stalls on the
download, on Rosetta, or on adding a chord pack.

This differs from `test` on purpose. `test` starts from a golden VM with SIP off and permissions
already granted, to test the app. `journey` tests the way in, so it starts from the pristine image
with SIP on, and sets Gatekeeper to the default of a new Mac (the image turns it off). Accessibility
is granted by clicking the switch in System Settings and typing the password, and steps are driven
by the text on screen, read with Vision on the host (`screen.ts`), so a step fails if the words
someone is told to look for aren't there. SSH only checks results.

Gatekeeper's prompt only appears for a notarized DMG. A local build isn't, so the run removes the
quarantine mark from the download and never sees the prompt. To cover it before a release, pass a
notarized DMG with `--dmg` (see [Code signing](#code-signing)); the run then keeps the mark.
`--published` also covers it, but only exercises what has been released, so it fails at the setup
steps until a release includes them.

Every command checks the DMG on the host before a VM boots (`checkDownload` in `gatekeeper.ts`). It
fails if the app in it could load code from outside itself, which is what kept the notarized 0.2.0
from opening (see [Releases](#releases)), and if the disk image and the app aren't either both
notarized with tickets stapled or both not. Any `--release` but a beta must be notarized. The
journey checks the file Safari downloaded the same way, so `--published` is covered too, and with
Gatekeeper on it also checks in the VM:

- the VM's `spctl` takes the download and the installed app as notarized;
- opening Chord brings Gatekeeper's question, not a refusal such as "Apple could not verify
  “Chord” is free of malware", which fails the step with the reason from the VM's log;
- the VM's log has XProtect's verdict on the first launch: notarized, no malware type, and no
  rpath or library it rejected.

The VM's macOS may be older than users' and miss checks they run: 0.1.0 passed the journey with the
rpath that got 0.2.0 refused. `journey.md` notes the VM's macOS and XProtect versions and whether
its XProtect checks load paths. The host's check covers that either way.

To explore as a new user would, one step at a time, and to see what's confusing before scripting
it, start a pristine VM and drive it with `ui`:

```sh
vpx _e2e-macos fresh
vpx _e2e-macos ui shot                      # prints a screenshot's path and the text on screen
vpx _e2e-macos ui click "Download for Mac"  # or: ui click <x> <y>
vpx _e2e-macos ui drag <x1> <y1> <x2> <y2>
vpx _e2e-macos ui type "hello"              # also: ui key cmd+space, ui chord /s, ui wait "text"
vpx _e2e-macos down
```

Coordinates are framebuffer pixels: twice the display's points, so the 1440x900 display is 2880x1800.

A few things that cost time to find:

- Don't connect to a VM's VNC server repeatedly. Virtualization.framework's server crashes the
  whole VM when clients come and go on a busy screen (`VncClient.close` has the details), so `ui`
  keeps one connection in a background server for the VM's life, and `journey` uses one connection.
- The server ignores scroll wheel events. Drag the scrollbar, or use the keyboard.
- The guest has no developer tools, deliberately. Any `git` or `python3` run in it brings up the
  prompt to install them, the same one Chord must never cause.
- A guest reboot stops `tart run`. Shut the guest down and run it again instead.

## First-run setup

New installs open `/onboarding` instead of Settings (`routes/settings/onboarding/index`). Its steps
come straight from watching someone new try to set up Chord without help, so please keep them
plain-spoken and tell people exactly what to click, in the words on the button. `Settings → General`
reopens it.

`isOnboardingComplete` in the settings observable is the source of truth. The first launch that
finds nothing stored decides and stores it: repositories on disk mean an install from before
onboarding, which skips it. Setup continues by itself when the permission observable flips, and
`AppSettings::init` brings the window back from System Settings at that moment. The practice step
listens to `state:app-mode` and `state:chord-input` directly, because a chord that runs is reported
and cleared too quickly for rendered state to see it.

## Releases

The disk image comes from `vpx _make-dmg`, not Tauri, whose window is blank on CI because Finder
can't be scripted there. `dmg-layout.ts` writes the `.DS_Store` that arranges the window, and its
test holds it to the exact bytes of a released image. The background image is checked in under
`packages/dev/improve/chord/configs/release/macos/@assets/dmg`; change it by editing
`dmg-background.swift` and running `vpx _gen-dmg-background`.

Every push to `staging` or `production` runs [`.github/workflows/release.yaml`](.github/workflows/release.yaml),
which builds the app for Apple Silicon, Intel Macs, Linux x86-64, and Windows x86-64. All builds must succeed and upload assets before the draft is published. Windows uses an NSIS installer. Linux ships an AppImage for self-updates and a Debian package for system package management.
Production releases are tagged `v<version>` and titled `Chord <version>`; beta prereleases are
tagged `v<version>-beta` and titled `Chord <version> Beta`. Each gets its own publication date and
retains its downloads. Production is marked as the repository's latest release, so
`https://github.com/KeyChord/Chord/releases/latest` always serves production. Beta and
production are the same app, `com.leonsilicon.chord`, so switching channels keeps settings,
packages and permissions; local development uses `com.leonsilicon.chord.development`. (Until
0.4.4, beta was a separate `com.leonsilicon.chord.beta` app named "Chord (Beta)".) Production
download links stay stable through `releases/latest/download/<asset>`. The rolling `beta` release
keeps its disk images and `latest.json` current for download links and beta updates; the manifest
points at archives on the new versioned prerelease. The old rolling `prod` release and
all older updater archives remain available for pending downloads.

After publication, the `deploy-website` job dispatches `deploy.yaml` in `KeyChord/trychord.app`.
A beta release from `staging` refreshes `staging.trychord.app` from the website's `staging` branch.
A stable release from `production` refreshes `trychord.app` from the website's `production` branch.
Chord's `website-deploy` environment allows both desktop release branches and provides
`WEBSITE_DEPLOY_APP_CLIENT_ID` (a variable) and
`WEBSITE_DEPLOY_APP_PRIVATE_KEY` (a secret). The private GitHub App is installed on
`KeyChord/trychord.app` with Actions read and write access. If dispatch fails after publication,
rerun the failed job to retry the deploy.

Installed copies find updates in `latest.json`, which the publish job writes beside the signed
`.app.tar.gz` archives. They check at launch and once a day, and offer a higher version on a card
in the bottom left of Settings and in the tray menu. With **Settings → Experiments → Beta updates**
on, they also read the rolling `beta` release's `latest.json` and offer whichever release is newer;
a build from `staging` (compiled with `CHORD_RELEASE_CHANNEL=beta`) starts with it on, and turning
it off waits for the next stable release rather than going back. Nothing downloads until someone clicks Update,
which checks again first, installs the newest release and restarts into it straight away. (Through
0.4.7 the old build kept running until someone restarted it. macOS refused its package workers
Accessibility access, because installing deletes the old bundle, so their chords only beeped.) Each archive is named after its version and a hash of its contents, such as
`Chord-0.2.9-aarch64-<hash>.app.tar.gz`, and is never replaced or deleted: a copy that can't check
again still downloads exactly the bytes its signature covers. (Through 0.2.8 every release
overwrote `Chord-<arch>.app.tar.gz`, so an offer older than the newest release failed with "The
signature verification failed".) So raise `version` in
`apps/chord-tauri/src-tauri/tauri.conf.json` and `Cargo.toml`
for every release on a channel: the publish job refuses one that isn't higher than what's out on
that channel or would reuse an existing release tag. An interrupted draft can be retried from its
original commit, and so can a beta that was published before the rolling `beta` release was
updated. Promoting the same version from beta to production is allowed. To try
an update without releasing, start a release build with `CHORD_UPDATE_ENDPOINT` set to another
`latest.json`; what it lists must still carry this repository's updater signature.

Chord installs the packages pinned in `apps/chord-tauri/data/default-packages.toml` on first launch,
a few at a time, and loads each one's chords as it arrives.

### Package releases

A package repository releases by pushing its `production` branch, and publishes pre-releases on
its `staging` branch, like Chord itself. At launch and every hour, Chord lists every installed
repository's `production` and `staging` branches (without downloading anything) and moves the
install to the newest release, then reloads the chords. Choosing **Use Pre-releases** in a
package's actions menu under **Settings → Chords → Packages** makes it follow `staging` instead,
falling back to `production` in a repository without one, like VS Code's pre-release extensions.
**Update** on a package applies the same rule now; a repository with neither branch updates to its
default branch, and an automatic check leaves it where it is.

Chord skips a release whose chords files need a newer Chord (`[meta] chord`) and keeps the
installed commit, so it updates once Chord does. The pins in `default-packages.toml` only decide
what a new install starts from before its first check.

In `KeyChord/chords`, `trunk` is development: the Sync workflow mirrors each package from `trunk`,
`staging` and `production` to the same branch of its mirror. To release every package, promote
`trunk` the same way as Chord's branches below.

When the defaults gain a package, an existing install gets it once, on its first launch after the
update; `builtin-packages.json` in the app data folder records which built-in packages it has had,
so one the user removed stays removed. A package counts once it's installed, so the next launch
tries one that failed again. When you change the set, keep the one it replaces in the
file's `[[previous]]` list. A package the defaults drop is removed while it's still at a revision
listed there, and the list tells Chord which set an install from before `builtin-packages.json`
was set up with. Keep a package's pin when its contents haven't changed. The mirror sync keeps an unchanged package's mirror commit for the same
reason.

To publish a beta prerelease, promote a commit from `trunk` to `staging`:

```sh
jj bookmark set staging -r trunk
jj git push -b staging
```

To publish a tested staging commit as a stable release, promote it to `production`:

```sh
jj git fetch
jj bookmark set production -r staging@origin
jj git push -b production
```

To see a build through notarization before publishing it, run the workflow by hand from any other
branch. It does everything except publish, and leaves the result as the run's artifacts:

```sh
gh workflow run release --ref trunk
gh run download <run id> --name chord-aarch64 --dir target/e2e/ci
vpx _e2e-macos journey --dmg target/e2e/ci/Chord-aarch64.dmg --site <local site>
```

Notarized isn't enough. Chord turns library validation off (see `Entitlements.plist`), so XProtect
also refuses an app that could load a library from outside itself, with the same "Apple could not
verify “Chord” is free of malware" an unnotarized app gets. 0.2.0 shipped like that: its rpath
started with the runner's `/Users/runner/work/_temp/bun-embed`. `build.rs` now adds rbun's directory
only to development builds (`tauri_build::is_dev()`), so a `tauri build` binary searches only
`@executable_path/../Frameworks`, and a production build run straight from `target/` can't find the
runtime. The release workflow and `vpx _release-macos` stop before publishing if
`vpx _check-load-paths <app>` finds a library or rpath outside the app and the system.

They also stop if `vpx _check-jit <app>`, which runs a script on the signed app's own Bun, finds no
JIT. The hardened runtime refuses it without the `allow-jit` entitlement, and Bun then falls back to
its interpreter without a word: 0.4.8 shipped like that, with slow handlers and no `bun:ffi`.
`vpx _dev` and `cargo test` can't show this, because neither signs with the hardened runtime;
`_setup-dev` builds do.

CI cannot build the vendored Bun itself — that takes ~30 minutes. Instead
[`KeyChord/rbun`](https://github.com/KeyChord/rbun) builds `libbun_embed.dylib` when Bun or its patches
change and publishes it in a `bun-embed-<sha>-abi<version>` release; Chord's workflow downloads it and
points the build at it with `RBUN_BUN_LIB_DIR` plus a generated overlay config that overrides
`bundle.macOS.frameworks`. Both repos are checked out side by side so that the relative `rbun` path
in `Cargo.toml` resolves — the dylib satisfies the linker, but cargo still needs rbun's source
manifest. The workflow downloads the release that `releaseTag` in rbun's `npm/rbun/package.json` names,
because Chord links against that version's embedding API. After bumping rbun, let its
`build-bun-embed` workflow finish for both architectures before the next Chord release build.
The Intel runtime is built on `macos-15-intel` using prebuilt LLVM tools from conda-forge, avoiding
the Homebrew LLVM source build that previously exceeded the job limit.

### Code signing

Release builds are signed with the Developer ID certificate, and both the app and the disk image are
notarized and stapled. Gatekeeper assesses them separately, so check both:

```sh
vpx _notarize --check /Applications/Chord.app Chord-aarch64.dmg
```

Under the hood that's `spctl -a -vv` on the app and `spctl -a -vv -t open --context context:primary-signature`
on the disk image, each of which must report exactly `source=Notarized Developer ID`, and
`xcrun stapler validate`. Be careful searching that output: `source=Unnotarized Developer ID`
contains the word too.

To notarize from your own Mac, save your Apple credentials in the keychain once, then release with
the Developer ID certificate (`tauri.conf.json` names a development one, which Apple won't notarize):

```sh
xcrun notarytool store-credentials chord
APPLE_SIGNING_IDENTITY="Developer ID Application: …" CHORD_NOTARY_PROFILE=chord vpx _release-macos
```

The secrets below live at the organization level (they do not appear in `gh secret list`, which
shows only repository secrets). Each signing step is individually gated on its secret. Without them
`beta` still produces an ad-hoc signed build, but any other build fails, because Gatekeeper would
refuse it for every new user.

| Secret | Effect |
| --- | --- |
| `APPLE_DEVELOPER_CERTIFICATE_FILE_BASE64`, `APPLE_DEVELOPER_CERTIFICATE_PASSWORD` | Signs with a Developer ID certificate instead of ad-hoc |
| `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` | Notarizes and staples the app and the disk image |
| `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Produces the signed updater archive and the signature that `latest.json` carries |

The updater artifact is only built when `TAURI_SIGNING_PRIVATE_KEY` is set: Tauri fails the build if
an updater bundle is requested while `plugins.updater.pubkey` is configured without a private key.
Generate the keypair with `bun tauri signer generate -w ~/.tauri/chord.key`.
