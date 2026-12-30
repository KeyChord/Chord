# Bug fixes still to check by hand

The slop audit's bug fixes are on `trunk` in Chord and chords. This lists what each fix's author said was still to check on 2026-12-28. Later test runs may have covered some of it.

## desktop-apps (Chord)

- **On Linux and Windows every package load starts another endless process-polling thread, so app launch and quit callbacks fire many times** No automated test exists. On Linux or Windows, load two JavaScript packages, reload one several times, and check that there is one chord-lifecycle thread and that onAppLaunch fires once per launch.
- **App names and icons never appear in Settings because their loader is never called** Run `cargo test --lib an_installed_app_has_a_name_and_icon` on macOS. Then start Chord and open Settings > Chords, Local Chords and Global Shortcuts: installed apps should show names and icons, and startup must not hang.
- **setAppNeedsRelaunch has no visible effect although scripting.md promises a relaunch button** Run `bun test packages/dev/improve/chord/routes/settings/chords/index/settings-chords-page.test.tsx`. On a Mac, have a package call setAppNeedsRelaunch for an installed app and click Relaunch: it should quit, reopen and leave the list. Repeat with an unsaved document open: the mark should stay.
- **Placeholders in a personal package cannot be given keys anywhere in Settings** Run settings-chords-page.test.tsx. Manually: add a placeholder with no default to a personal package, enter keys under Local Chords, and check that its chords start working.
- **Failed saves of package order and default prefix are reported twice** No new test covers these four; query-client.test.ts covers only the general rule. Type a letter in Default global prefix: only the inline message should appear, with no toast.
- **Settings shows the vendored chords-menu placeholder and chords in every package that embeds it, and editing that placeholder does nothing** Run settings-chords-page.test.tsx. Manually: the Chess card should show only Chess chords, no Menu bar prefix, and the Chess icon.

## keys-shortcuts (Chord)

- **A shortcut that fails partway leaves its modifier held down on Windows and Linux** Not compiled or run. Run the Rust lib tests a_key_that_cannot_be_injected_leaves_no_modifier_held (by reading, it fails without the fix), failed_shortcut_restores_only_modifiers_still_held_by_the_user, forwarded_leader_is_suppressed_by_side_and_explicit_modifiers_are_injected and shortcut_steps_carry_modifiers_to_media_keys_until_release. On Windows, run a chord with shortcut = 'ControlLeft+BrightnessUp', then type a letter: it must not act as Ctrl+letter.
- **macOS shortcuts with Home, End, PageUp, PageDown, forward Delete, Insert or keypad keys always fail** Not compiled or run. Run the macOS lib test macos_shortcut_keys_that_rdev_cannot_name_are_sent_by_key_code. On a Mac, run the Warp chords st (home) and sb (end) and the VS Code chords zi, zo and zr. rdev overwrites the event flags, so these events lack the keypad and fn flags of a real press; check that the apps accept them.
- **'cmdorctrl' and 'commandorcontrol' mean the Windows/Super key on Linux and Windows** Not compiled or run. Run the test command_or_control_is_the_main_modifier_of_the_platform on Linux or Windows; on macOS it also passes without the fix.
- **A single uppercase letter is rejected as a key name although the match lists it** Not compiled or run. Run the test an_uppercase_letter_names_a_shortcut_key_but_is_no_sequence_key and the other sequence, macro and chords_file lib tests.
- **Shortcuts using the keypad decimal or equals key fail on macOS** Not compiled or run. The test macos_shortcut_keys_that_rdev_cannot_name_are_sent_by_key_code covers both keys. On a Mac, run a chord with shortcut = 'numdec' in a text field and check that a decimal point appears.
- **Uppercase single letters are rejected although the parser lists them as accepted** Not compiled or run. Run the test an_uppercase_letter_names_a_shortcut_key_but_is_no_sequence_key, and call sendKey({ key: "A" }) from a handler on a Mac.
- **`numdec` and NumpadEqual shortcuts always fail on macOS** Not compiled or run. On a Mac, record a global shortcut with the keypad decimal key in Settings and trigger the chord that sends it.

## package-store (Chord)

- **One leftover folder in the old config directory stops every package from loading** Reviewed by reading only; nothing was compiled or run. Run cargo test --lib package_store in apps/chord-tauri/src-tauri. By hand: put a folder in both <app config dir>/packages/foo and ~/.chord/packages/.sources/config/<id>/foo, launch Chord, and check that the other packages load and both folders are still there.
- **On Linux and Windows, removing every built-in package brings them all back at the next launch** Reviewed by reading only; nothing was compiled or run. Run cargo test --lib core_protection_tests in apps/chord-tauri/src-tauri. By hand on Linux or Windows: remove all seven built-in packages, restart Chord, and check that none are downloaded again.

## js-runtime (Chord)

- **One package's long mouse press blocks host calls from every other package** Not compiled or run, and there is no test because the function needs a running app handle. Manual step: package A calls mouse({action:'click', x, y, pressDurationMs: 5000}); during the press, package B calls tap(). The tap should happen at once.
- **On Linux and Windows, click after a latched down fails instead of releasing the button first** Not compiled for Linux or Windows, and there is no test because this code sends real input. Manual step on both: from one package run mouse({action:'down',x,y}), then mouse({action:'click',x,y}). The button should be released, then clicked, with no error.
- **On macOS, 'chord run file export' exits 0 after an unhandled error** Not compiled or run. Run the ignored test a_script_exits_with_its_code with CHORD_PACKAGE_TEST_HOST set to a fresh chord build; without the fix its new error case hangs instead of failing. process.argv has no test. By reading, if an unhandled error happens while the export still awaits a promise that never settles, `chord run` keeps waiting, and `chord bun` does the same with a top-level await. I left that alone because the reported bug is about errors after the export returned.
- **Stopping a worker on purpose during an action is logged and reported as a crash (low severity)** Not compiled or run. Run the ignored test stopping_a_busy_worker_is_not_reported_as_a_crash with CHORD_PACKAGE_TEST_HOST set. It checks the error text, not that the log entry is missing.
- **Portable runtime treats omitted TOML fields as set: undefined is compared with !== null** Not run. Run bun test ./apps/chord-tauri/src-tauri/src/bun_js/portable-runtime.test.ts. By reading, its second test fails without the focusedWindowId change, but it would still pass without the sequenceId and assignTo changes.
- **`resolvePackageFile` gives a different path for vendored packages on Linux and Windows than on macOS** Not run. The first test in portable-runtime.test.ts covers chords/, js/ and target/ for a vendored module. The backslash case needs a run on Windows: call resolveNativeModulePath from a vendored module. A package vendored inside another vendored package still gets a different path than on macOS, because Rust handles one level and this code handles several. That was so before, and I left it alone.

## package-manager (Chord)

- **JavaScript handlers get a wrong chordsFileAppId on Windows** Not compiled or run, and there is no test because the fault only shows with Windows paths. On Windows, load a package with chords\com\vendor\app\windows.toml whose handler logs this.chordsFileAppId, and expect com.vendor.app.
- **Any non-TOML file under chords/ is parsed as a chords file and reported as a package error** Not compiled or run. Run the Rust test reads_only_toml_files_as_chords_files in chord_package_registry/local.rs.
- **Chord compiles vendored chords files and registers their handlers although their chords can never match** Not compiled or run, and no test covers the skip, because load_package needs a running app handle. Load a package that bundles chords-menu without importing it: expect no menu.js or tray.js registrations for it in the log. With @keychord/chords-menu also enabled, check that menu chords and hints still work. Also load a package that imports a vendored file and check that its chords run.
- **Hint Panel cannot match app chords files on Windows** Not type-checked or run. Run the test "the frontmost app's chords show when paths have Windows separators" in chords-page.test.tsx. On Windows, open the panel over an app that has its own windows.toml.

## vscode (chords)

- **VS Code Split Left/Right/Up/Down/Orthogonal all send the same keys on Linux and Windows** No tests were run; I only parsed the TOML files with Bun. Run `vp run test` in @keychord/chords-vscode. Then, on Linux or Windows with Command Server installed, type sl, sr, su, sd and so in VS Code and check each split direction.
- **Three macOS VS Code terminal chords send a corrupted command id** Run `vp run test` in @keychord/chords-vscode. Then, on macOS with Command Server installed, type tn, tt and wt in VS Code and in Cursor, and type tt once while the terminal has focus.
- **macOS 'dd' runs a command called Debug** Cursor's own command list was not checked. On macOS with Command Server installed, type dd in VS Code and in Cursor and check that the picker opens.
- **macOS History Back/Forward chords use keys Chord cannot press** No test covers this. On macOS with Command Server installed, jump between two files in VS Code, then type hb and hf.
- **macOS 'File: Trash' presses the permanent-delete shortcut** No test covers this. On macOS with Command Server installed, select a throwaway file in the Explorer, type ft and check that the file is in the Trash.
- **macOS 'QA: Show Recent Output' reruns the last tests** Not viewed in Chord. After the package is rebuilt, open the chord list for VS Code on macOS and check the name of qs.

## native-check (chords)

- **moon does not rebuild an add-on when its Rust declaration (rex/) changes** Nothing was run. Warm the cache with `moon run ':build-native'`, edit only @keychord/chords-com.apple.Safari/rex/src/rex.rs and run it again: Safari should rebuild. The test "moon rebuilds every package with native code, so none is checked against itself" covers the input lists.
- **native:check never rebuilds the vendored copies of menu.node, so stale copies always pass** Not run. The test "reports vendored copies that are older than the add-on they were copied from" covers it, and by reading it fails on the old code. For a real check, change chords-menu's Swift code, commit only that package's rebuilt files and run `vp run native:check`: it should list the vendored copies.
- **native:check probably crashes on a genuine rebuild, because the content-hashed js/native/\*.node files it snapshotted no longer exist** Not run. The tests "passes and puts the local files back when a relink changes no machine code" and "reports every copy and keeps the rebuild when the machine code changed" cover it. For a real check, delete .moon/cache and the packages' node_modules/.cache/chord/native, then run `vp run native:check` on a clean tree with current artifacts: it should pass and leave js/ and target/ unchanged in git status.
- **91 committed js/package.json.js bundles carry an old displayName** The test was not run and should fail until the bundles are rebuilt. After `vp run build`, run `bun test --isolate src/__tests__/chord-files.test.ts` in @keychord/chordtest. This also shows whether Bun's TOML parser and the smol-toml parser used by the build agree on every file.

## click-livesplit-web (chords)

- **On Linux and Windows, clicking or starting a new drag while a button is latched fails instead of releasing it first** Not compiled or run. On Linux or Windows with a Chord build containing 8ce2237, type ;c13- then ;c55 (expect a release, then a click, no error), and ;c13- then ;c-28 (expect a release, then a new drag).
- **Re-enabling LiveSplit milliseconds on a partly changed layout overwrites the remembered accuracies** Not run. Run **tests**/page.test.ts in @keychord/chords-livesplit, especially 'toggling a partly edited layout keeps the accuracies remembered earlier'. By hand in LiveSplit One: press v,tm, add a component in the layout editor and close it, then press v,tm twice; Splits should return to its first accuracy.
- **Latent: the web PLACEHOLDER action searches for the placeholder including the terminating dot**
- **** Not built or run. The committed js/package.json.js is out of date until vp pack, so the bundle comparison in chordtest's chord-files.test.ts should fail until then. After vp install and vp pack, run web-desktop.test.ts and chord-files.test.ts, then the package's macos.vm.test.ts in the VM. On macOS, check that Chord loads the package without an error.

## release (Chord)

- **A failure after the versioned beta is published cannot be retried, leaving the rolling beta updater feed stale** Nothing was run. Run bun test packages/dev/improve/chord/configs/release/macos/publish.test.ts; the new test is 'a published beta missing from the rolling release is finished from its own files'. It imitates gh, so the real `gh release download` step is only exercised by a real interrupted staging release.
- **Without the Apple certificate secret, the staging build fails instead of falling back to ad-hoc signing** Nothing was run and no test covers it. The saved tauri sources were not checked to be exactly the pinned 2.12.3. Run the release workflow by hand in a fork without the secrets: 'Build Tauri app' should finish with an ad-hoc signature, and 'Stage assets' then fails on purpose on any branch except staging. The next normal release run would confirm the signed path.
- **The documented vpx \_release-macos command fails unless the updater signing key is set** Nothing was run and no test covers it. Run the command under 'Code signing' in development.md without TAURI_SIGNING_PRIVATE_KEY: it should get past the build, notarize, make the DMG and print 'updater artifact left unsigned'.

## sequences (Chord)

- **Quoted text of a chord run from the CLI or a link is written to the log, although describe_run promises it never is** Nothing was compiled or run. Run the Rust lib test run_log_names_the_chord_and_its_tasks_but_never_typed_text. Then run `chord "'hunter2'"` and `chord "'Hunter2'"` against a development build and check that neither text is in the log at the info level. Known remainder: in a run of several steps, the error `No chord found for "…"` still prints the full keys of an ordinary chord step that has a `'` in the middle, for example after a forgotten Enter. By the grammar that is not quoted text, so I left it.
- **serialize_with_quotes gives insert-mode text to a '' pair inside an ordinary chord** Nothing was compiled, type-checked or run. Run the Rust lib tests insert_mode_text_belongs_to_quotes_that_start_a_step, blocks_keep_their_quote_texts and typed_quotes_dispatch_their_insert_mode_text, and bun test on chord-tokens.test.ts and chords-page.test.tsx in packages/dev/improve/chord/routes/chords/index.
- **ChordTrigger serializes a regex trigger as `pattern`, but its declared TypeScript type says `regex`** Nothing was compiled or run. Run the Rust lib test a_pattern_serializes_as_its_declared_typescript_type.

## personal-onboarding (Chord)

- **Adding a chord from onboarding fails when the [chords] header has a trailing comment or inner spaces** Not compiled or run. Run the Rust test inserting_a_chord_finds_the_table_however_its_header_is_written; by reading, it fails without the fix.
- **Adding a chord from onboarding fails when the [chords] header has a trailing comment** Same test as b006-b1.
- **Adding a chord from onboarding fails after the user deletes the starter chords file** Not compiled or run. Run the Rust test adding_a_chord_starts_a_deleted_file_again.
- **On Windows, My Chords lists files with backslashes, so Add File cannot find or open them** Not compiled and not run on Windows. No new test: the existing assertion on listed files in every_visible_folder_loads_in_name_order_and_broken_ones_are_reported should fail on Windows without the fix, but the audit notes say Windows CI does not run this module. Manual step on Windows: Settings > My Chords > Add File for an app; the editor should open, and adding the same app again should open the existing file.
- **The starter chords file shows macOS-only commands on Linux and Windows** Not compiled on any platform, and no test was added. Manual step on Linux and Windows: create a package in My Chords, uncomment the examples and run them.
- **On Windows, onboarding never notices that the default chords folder is blocked** Not run. Run first-chord.test.ts, test "notices a blocked folder on Windows"; by reading, it fails without the fix.
- **The blocked-folder warning says 'on your Mac' on Linux and Windows** Not run. Run onboarding-page.test.tsx, test "a chords folder Chord may not use explains why and offers to allow it".

## locks-caps (Chord)

- **Two production-priority instances can knock input ownership away from each other** Not compiled or run. By reading, the lease.rs test another_production_instance_checking_priority_does_not_end_ownership fails on the old code; run it together with the other lease.rs tests, above all development_preempts_only_after_production_quiesces. A mistaken yield is still possible if separate lock attempts collide at two of the three steps, which needs unlucky scheduling or a third instance.
- **A failed first takeover of the Caps key is never retried** Not compiled or run, and there is no automated test because AppKeyboard needs a live Tauri app and the system key mapping table. On a test machine or VM: make <local data dir>/com.leonsilicon.chord/caps-remap-v1 and ~/Library/LaunchAgents unwritable, with no existing guardian plist, and start Chord. Expect 'Failed to register the Caps guardian' and 'Failed to take over the Caps key (retrying in ...)'. Restore write access: 'Registered the Caps guardian agent' and 'Took over the Caps key' should follow within 30 s. Then kill Chord with SIGKILL and check that Caps Lock works again. If the guardian fails but the takeover succeeds, registration waits for the next install or restore.
- **On a shared Linux machine a leftover or live lock file of another user stops Chord from starting** Not compiled; the import removal in lib.rs needs a build on macOS, Linux and Windows. Manual check on Linux: as user A create /tmp/com.leonsilicon.chord.lock with mode 0644, then start Chord as user B; the lock file should no longer stop it from starting.

## cli-install (Chord)

- **Installing the command line tool from the Linux AppImage links to a temporary mount path** Nothing was compiled or run. The AppRun and OWD behaviour was read from the AppImage and Tauri sources, not observed, and the folder change has no automated test. Run the Linux-only test app::settings::cli::tests::installs_the_app_image_rather_than_its_mount. By hand on Linux: run the AppImage, install the command, check that `readlink ~/.local/bin/chord` is the .AppImage path, quit Chord, then in another folder check that `chord exec pwd` prints that folder and that `chord run ./file.ts <export>` finds a relative file. Relaunch and check that Settings says Installed.
- **The Windows chord.cmd can fail when the install path has non-ASCII characters** The cmd.exe behaviour is reasoned, not observed. Run the Windows-only test app::settings::cli::tests::runs_an_executable_in_a_non_ascii_folder; it can only fail without the fix when the console is not already in code page 65001, and no release workflow step runs it. By hand: install under a profile such as C:\Users\José, install the command, run `chord --help` from cmd and PowerShell, and check that `chcp` prints the same number before and after.
- **After installing the command, Linux and Windows users are told to check /usr/local/bin** Not type-checked or rendered, and no test covers the wording. Open Settings > Command Line on Linux and Windows with the command installed and read the note.

## updater-links (Chord)

- **'Chord Is Up to Date' is shown when one of the two update checks failed** Nothing was compiled or run. Run the unit test finding_nothing_on_one_channel_is_no_answer_when_the_other_failed in app/updater/updater.rs. By hand, in a release build with Beta updates on, block only one of the two latest.json requests, choose Check for Updates and expect 'Update Check Failed'.
- **Deep link error sends people to an "Add Repo" control that no longer exists** Not compiled, and no test covers the wording. Run open 'chord://add-package?repo=someone/other' and read the log.
- **Plausible: a chord: link that launches Chord is lost, because the URL handler is registered too late** Not compiled. That AppKit delivers the launching link before launch finishes is still an assumption, and there is no automated test. On a macOS VM with setup complete and Chord quit, run open 'chord://add-package?repo=KeyChord%2Fchords-vscode': the dialog should appear once over Settings → Chords as a sheet, and Chord should stay responsive while it is open (rfd falls back to a blocking dialog if NSApplication.isRunning is false at that moment). Repeat with Chord running, and on a fresh install, where the dialog should appear over first-run setup.
- **Debug tray item keeps saying 'Open Inspector' after the inspector is opened** Not compiled, and no test was added. In a development build on macOS, click Open Inspector in the tray menu, reopen the menu and expect Close Inspector, then click it and expect Open Inspector. If the window is hidden or closed some other way, the label stays old until the next menu rebuild.

## linux-windows (Chord)

- **Linux app list skips symlinked .desktop files, which includes Flatpak apps** Nothing was compiled or run. On Linux, run the Rust test lists_symlinked_desktop_files, then install a Flatpak app and check that it is listed and launches. That Flatpak exports symlinks is general knowledge, not checked on a machine.
- **A user's Hidden/NoDisplay override does not hide the system .desktop entry** Nothing was compiled or run. On Linux, run the Rust test hidden_user_entry_masks_the_system_entry.
- **Linux window titles come from WM_NAME decoded as UTF-8, so Latin-1 titles are garbled** Nothing was compiled or run. On Linux, run the Rust test decodes_latin_1_and_utf_8_wm_names. The _NET_WM_NAME read has no test: open a window with a non-ASCII title under X11 or XWayland and check getAppWindows. Two rare cases remain when _NET_WM_NAME is missing: COMPOUND_TEXT titles are not decoded properly, and a UTF-8 WM_NAME longer than the 1024 bytes Chord reads is decoded as Latin-1 if the cut falls inside a character (before this change only that last character was lost).
- **Windows: a physical Right Shift press is probably dropped by the keyboard hook** Nothing was compiled or run, and the extended flag was not seen on a real machine. On Windows, run the Rust test extended_scan_codes_identify_physical_keys, then set Right Shift as the Leader key and check that pressing and releasing the physical key works.

## chords-file (Chord)

- **A placeholder value starting with 0 is accepted in Settings, then removes the chords file and the row needed to undo it** Nothing was compiled or run. Run `cargo test --lib chords_file` in apps/chord-tauri/src-tauri; by reading, the new test a_saved_value_cannot_move_chords_into_the_zero_namespace would fail without the fix. No test covers the Settings command: set a package's `<>` placeholder to 0 in Settings and check that the row shows the error, the old value stays and the chords still work.
- **Only the first table of an array-valued chord is used; the rest are dropped without a warning** Not compiled or run, and there is no test because only a log line changes. Load chords-vscode on macOS and check the log for warnings about 'f[' and 'f]'.
- **Handler `args` that is not an array is ignored without an error** Not compiled or run, and there is no test because only log lines change. Load a package with `[on.beep]`, `file = 'beep.js'`, `args = 2` and check that the log names handler beep.

## settings-ui (Chord)

- **Package load errors and macro errors are cut to one line because .mac-row-subtitle overrides the Tailwind wrap classes** Not built or rendered, and there is no automated test. Put a long, multi-line error in a package's chords file, open Settings > Chords, expand the package and check that the whole message shows. Also look over the rows on Chords, Macros and Global Shortcuts.
- _*font-mono and text-destructive have no effect on elements styled by unlayered mac-* rules_* Not built or rendered. Check the fonts on Settings > Macros (macro names), Global Shortcuts (hotkey IDs) and Chords (prefix and placeholder inputs), in light and dark mode.
- **Failed saves are reported twice, inline and as a toast** Not run, and there is no automated test for these components. Edit a local chords file in Settings, change it on disk, then save: only the inline error should appear.
- **Failed saves show the same error twice, inline and as a toast** Not run. Make the move to Applications fail while running from the disk image: only the inline box should appear. After the followups, make a macro save fail and check for a single message.
- **Tooltip on the Accessibility "Enabled" button never appears, because the shared Button drops title** Not type-checked or run. With Accessibility granted, hover Enabled in Settings > General and check the tooltip and the button's alignment. I did not confirm from the library's types that passing title is now a type error.
- **The tooltip on the Accessibility "Enabled" button never appears because the shared Button drops `title`** Same manual check as b020-b0.
- **The 'Open in Finder' button has the same label on Linux and Windows** Not run, and there is no automated test. Open Settings > Chords > Local Chords on Windows and Linux and read the button.

## log-macros-ui (Chord)

- **The log's Find counter can show an impossible position such as '5 of 2'** Nothing was compiled or run. Run log-search.test.ts in packages/dev/improve/chord/routes/settings/log/index (test 'the selected match is followed as rows come and go, and is dropped with its row'). By hand: step to match 5 of 5, press Clear, let two matching lines arrive, and check that the counter reads '2 matches'.
- **The log search highlights the wrong characters after a letter whose lowercase form is longer** Nothing was compiled or run in the project; I only ran a small separate script to check how JavaScript lowercases these letters. Run log-search.test.ts (test 'matches after a letter whose lowercase form is longer keep their place'). By hand: run a chord command whose output has 'İ' before a word, search for that word, and check the highlight and the selection.
- **Macro and buffer text fields have no working save shortcut on Linux and Windows, and the hint shows the Mac key** Nothing was compiled or run. Run save-shortcut.test.ts and settings-macros-page.test.tsx in packages/dev/improve/chord/routes/settings/macros/index. No test covers the hint text or the real key event: on Linux and Windows, press Ctrl+Enter in a buffer and in a macro field, and check that it saves without adding a line break.
- **Macro and buffer editors save only with the Meta key, and show Mac key hints on every platform** Same checks as b027-b1. After the followup edit, open a Local Chords file on Linux or Windows, check that the hints read Ctrl+S and Ctrl+F, and check that both shortcuts work.
- **Macro editor cannot be saved with Ctrl+Enter on Linux and Windows** Same checks as b027-b1.

## dev-e2e (Chord)

- **vpx \_dev cannot start on Windows because it shells out to lsof** Run `bun test packages/dev/improve/chord/configs/dev/dev-session.test.ts`; its netstat sample is hand-written, not captured from Windows. On Windows, run `vpx _dev`, then a second `vpx _dev` (should refuse) and `vpx _dev --force` (should take over). This also shows whether the mprocs launcher in node_modules/.bin starts there.
- **resolveDmg crashes with ENOENT when src-tauri/target does not exist, even if a DMG was already built into target/e2e/build** Without apps/chord-tauri/src-tauri/target, run `vpx _e2e-macos test` once with and once without a DMG in target/e2e/build.
- **journey --intel without a DMG source uses the newest local build and serves it as the Intel DMG** Run `vpx _e2e-macos journey --intel` with no DMG source; it should stop at once with the new message.
- **e2e --release prod tests a retired old release, and current releases are not required to be notarized** Run `bun test packages/dev/improve/chord/configs/e2e/macos/gatekeeper.test.ts`, then `vpx _e2e-macos test --release v0.4.8`.
- **`_e2e-macos fresh` leaves its VM behind when preparing it fails** Temporarily lower the 180-second shutdown limit in bootFresh, run `vpx _e2e-macos fresh`, and check that `tart list` shows no chord-fresh VM.
- **e2e cannot grant Accessibility to an ad-hoc signed Chord, such as a beta built without a certificate** Run `vpx _e2e-macos test --dmg <ad-hoc signed DMG>` and check that Accessibility is granted and Chord starts.
- **The Secure Input e2e tests compile into a folder that may not exist** Delete target/e2e/bin and run `vpx _e2e-macos test packages/dev/improve/chord/configs/e2e/macos/secure-input.e2e.ts`.
- **The failure screenshot of a recorder test is taken after Terminal has been killed** Break the expected text in one recorder test, run it with `vpx _e2e-macos test <file>`, and check that the saved PNG shows the Terminal window. Then run the whole e2e suite once, because all eight recorder tests were edited.
- **A failed `ui` step leaves keys held down in the VM** On a `fresh` VM with a text field focused, run `vpx _e2e-macos ui chord /é` (fails), then `ui type hello`, and check that hello reaches the field.
- **`_e2e-macos down` cannot delete a VM that has already stopped, and forgets it** Run `vpx _e2e-macos up` and shut the guest down. `vpx _e2e-macos ssh --vm <name>` should say it is no longer running; without --vm it says 'no VM is running', not what the first report expected. Then run `vpx _e2e-macos down` and check that `tart list` no longer shows the VM.
- **The Instant Mode manual checklist cannot pass with its own fixture** Load the fixture in a development build, check that Settings shows no error for the package, and follow README scenarios 1 to 8 by hand.

## chromium (chords)

- **Google result chords (r1 to r9) and page scripting in Chromium browsers never work** Traced by reading only. To confirm, focus Chrome on a Google results page, enter Chord mode and type r1: no Result chord should be offered. Whether macOS blocks Chord's Apple events without the usage description is also untested: run a chord that executes an Applescript against Chrome in the installed app and see whether the Automation prompt appears.
- **Chromium Google-results chords (r1 to r9) can never run** Same manual check as b028-b0.
- **Google result chords r1 to r9 can never work** Same manual check as b028-b0.
- **Google result chords in chords-chromium can never work** Same manual check as b028-b0.
- **Every chords-chromium JS chord throws, because debugging is never enabled** Same manual check as b028-b0.
- **Google result chords would select a result but not open it** The selector was not checked against Google's live page. If the feature is rebuilt, test it on real results pages in English and another language.
- **chrome-remote-interface helper ignores the port it is given** Read only. Running bin/chrome-remote-interface.js by hand with a port other than 9222 would show it. If the helper is kept, the fix is CDP({ port: Number(port) }) and a rebuild of bin/.

## safari (chords)

- **Moving a Safari tab reports failure when the page changes its title during the drag** Checked by reading only; nothing was compiled, run or reproduced. After rebuilding the add-on, run `vp run test:macos -- @keychord/chords-com.apple.Safari`; the step 'tl on a tab that renames itself' should fail with the old add-on and succeed with the new one. Remaining limit: a different tab is still taken for the moved one if both tabs change title and the selection switches within the same drag, or if the two tabs have the same title (as before the fix).
- **moveTabGroup is documented as moving the tab group, but it switches to the adjacent one** Three generated copies still have the old comment until rex-codegen runs. After regenerating, `rg 'selected tab group one place' @keychord/chords-com.apple.Safari` should find nothing.

## instagram-spotify (chords)

- **One unresponsive Instagram page blocks macOS chords even when another page is focused** Nothing was compiled or run. Run `vp run test` in @keychord/chords-instagram; the test is 'an unresponsive Instagram page does not hold up the focused one' (by reading, the old loop would hang on it). How often a real Brave lists a stuck page before the focused one is unknown.
- **One unresponsive Instagram or Spotify page blocks every chord on macOS** Nothing was compiled or run. Run `vp run test` in @keychord/chords-instagram and @keychord/chords-spotify.
- **Search chord can focus the Messages search box instead of Instagram's navigation search** Nothing was compiled or run. Run `vp run test` in @keychord/chords-instagram; the test is 'Search does not mistake the Messages search field for the navigation search'. Then press gs on instagram.com/direct/inbox/ in the real app: the fix assumes the Messages field does not have the aria-label 'Search input' and that Instagram adds a new field for Search, and the live page was not checked.
- **Spotify and Instagram chords fail when an earlier page in the list does not answer the focus check** Nothing was compiled or run. The new handler tests in both packages cover a page that never answers. A page that closes its socket during the focus check takes the same rejection path but has no test of its own.
- **One unresponsive Spotify page blocks the focused one** Nothing was compiled or run. Run `vp run test` in @keychord/chords-spotify; the test is 'an unresponsive Spotify page does not hold up the focused one'. To see whether it can happen in practice, open http://127.0.0.1:9223/json/list with Spotify running and look for two xpui.app.spotify.com pages.

## menu-raycast (chords)

- **Menu and menu-bar chords fail for macOS apps that are bare executables, because focusedAppId is treated as a bundle identifier** Nothing was compiled or run. After the rebuild, run `vp run test` in @keychord/chords-menu (menu.test.ts checks the new argument order), then `vp run test:macos -- @keychord/chords-menu`. The VM test 'menu and menu-bar handlers act on a frontmost bare executable' assumes two things that reading cannot settle: macOS reports the copied fixture binary without a bundle identifier, and the directly spawned process becomes frontmost over the bundled fixture.
- **Unknown tray action error omits NOTCH from the accepted values** Not compiled or run. Run **tests**/tray-native.test.ts in @keychord/chords-menu, case 'rejects ["NOTCHH","",""]'. That test builds the add-on.
- **Tray click-type error recommends values the add-on rejects** Not compiled or run. **tests**/tray-native.test.ts, case 'rejects ["ITEM","0","middle"]', checks the accepted click types. No test checks the new menu bar selection wording, only its prefix.
- **Unknown tray action error leaves out NOTCH** Not compiled or run. Same test as b041-b0.
- **A mistyped media key reports the list of menu actions** Not compiled or run. **tests**/tray-native.test.ts, 'rejects an unknown media key with the keys it accepts', would show it.
- **Raycast VM test's failure diagnostics call readState on the raw add-on, which has no such export** Not type-checked or run. js/handler.js bundles its own copy of the Rex loader, so the test opens the same .node file a second time in one process. In Rex's source each registration makes its own host and module object, so this should work, but I did not confirm that Chord's Bun registers the add-on again. If the add-on itself cannot be loaded, loadRexLibrary throws and replaces the rethrown error, though the original is logged first. To check, make raycast.integration.ts fail (for example, expect a wrong activation) and run `vp run test:macos -- @keychord/chords-raycast`: it should print the Raycast state and fixture events, then fail with the original error.

## docs-names (chords)

- **'App bindings' link is broken in six package readmes**
- **Maps readme links to a chord file path that does not exist**
- **News readme links to a bindings file that does not exist**
- **Readme links to app bindings point at a folder that does not exist**
- **Misspelled chord name shown to users: 'Hierarchially'** After the rebuild, the js/package.json.js test in chordtest's chord-files.test.ts should no longer list ActivityMonitor.
- **Repeat examples in the chords docs use the pre-0-prefix syntax and no longer repeat anything** Checked against the parser source only. Type 03;w] in an app with several windows on macOS; it should advance three windows.
- **The documented mirror dry-run command uses a branch the script rejects** The command was not run. Run it as written in the readme's repository mirrors section; it should create local snapshots without contacting GitHub.
- **Documented local mirror dry run always fails** Same dry run as dead-packages-0-b1.
- **The documented local dry run of the mirror sync always throws** Same dry run as dead-packages-0-b1.
- **Six packages' tsconfig.json require `@keychord/types`, which is not installed** Nothing was type-checked. After an install, run tsc --noEmit -p on each of the six tsconfig.json files; there should be no TS2688 or TS2664 and no missing 'chord' module. Other, older type errors may appear.
- **Messages filter chords use only the direct View path, while their own test expects a "Filter By" submenu on some systems (possible bug)** On macOS 26 or 27, signed in to Messages with unknown-sender screening on, open the View menu and see whether Known Senders and Unknown Senders are directly in it or under Filter By. If they are under Filter By, change gk and gu to BY_FIRST_PATH with both paths, as gn does.
- **Messages 'ga' lost its "All Messages" menu title (possible bug on older macOS)** Not run on any macOS version, and the title on macOS 26 is not established. On macOS 15, choose Unread Messages in Messages and type ga; all conversations should come back. The MobileSMS bindings.vm.test.ts covers only the title Messages; no test covers the older title.
- **WhatsApp vx is named "Decline / End Call" but only ends calls** Have someone call WhatsApp on the Mac and type vx while it rings. If the call is not declined, make vx press CallUI_DeclineButton when it is present and otherwise use End call (src/js/whatsapp.ts), and add an INCOMING_CALL case to the integration test. If it is declined, only the readme needs to say that vx also declines.

## chordtest-rift (chords)

- **The VM test harness expects no default packages, but Chord 0.4.6 and later installs all of them** Not compiled or run. Run `vp run test:macos -- @keychord/chords-modifiers` with Chord 0.4.6 or later. chords.log should have no 'Installing the new built-in packages' line, and ~/.chord/packages/.sources in the guest should hold no downloaded packages.
- **VM package check builds add-ons from source, then validates the old shipped binaries instead** Not compiled or run. In the VM, run `vp run test:macos -- @keychord/chords-com.apple.ScreenContinuity` and the same for @keychord/chords-spaces; both should print package-macos-ok. Then break the chords-spaces Swift source so the add-on builds without its Rex `module` export, leave target/ alone, and rerun: it should fail with 'addon has no Rex Node half'.
- **Rift live test uses the old key layout, so its first step moves the user's focused window** Not compiled or run. Run `vp run test:live` in @keychord/chords-rift on a Mac with Rift running, two adjacent empty workspaces and an ordinary window focused. It should pass and leave that window on its workspace. The new master/stack steps assume `rift-cli query layout` shows a swap as soon as the command returns.
