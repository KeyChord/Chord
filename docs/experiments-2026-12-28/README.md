# Experiments of 2026-12-28

Local work that was never meant for `trunk`, written down before its branches and files were deleted from Leon's Mac on 2026-12-30. The code itself is gone. This says what each piece was, so that it can be made again.

## 10x Win Hunt

A search for things Chord could do ten times faster or smaller. What it found is on `trunk`, with the measurements in each pull request: #4 to #13. The branches below held only the throwaway benchmarks and one unfinished prototype.

| Branch           | What it was                                                                                                                                                          |
| ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `hunt-idle`      | A small Rust program (`bench-idle`) that counted what the Accessibility and workspace listeners cost while nothing happens.                                          |
| `hunt-keys`      | A harness around the real matching, parsing, dispatch and capture code for one key press. Also a prototype that looks chords up in a hash of key triggers per scope. |
| `hunt-memory`    | Heap size of each part of a loaded package, and memory of real package workers, one at a time and all together.                                                      |
| `hunt-net`       | Package downloads and update checks, one by one and in parallel, against a server chosen by an environment variable.                                                 |
| `hunt-picker`    | The Open/Save panel scan before and after its fix, interleaved (`bench-picker`).                                                                                     |
| `hunt-startup`   | The package load, phase by phase and with real workers, and which packages a reload keeps.                                                                           |
| `hunt-storage`   | System calls and time of the package store, installed apps, JSON store and log.                                                                                      |
| `hunt-ui`        | The size of what Chord sends its windows, and what trimmed Hint Panel data would save.                                                                               |
| `hunt-vm-checks` | Scripts (`vc*.ts`) that checked the pull requests in a macOS VM: first run, install, reload, remove, JIT, scrolling.                                                 |

### Unfinished: install the current release directly on the first launch

Branch `10wh/direct-first-install`. On its first launch, Chord installs the pinned commit of each default package and then updates it. The prototype looked up the current release and installed that, and fell back to the pin when either step failed. It changed `git_repos_store.rs` and `git.rs`.

It stopped because the chords arrive later than with the pinned commits, and because the first-run journey would no longer test the pins.

## Slop audit

An audit of Chord, chords and homebrew-tap for low-value code: 809 findings in 15 categories, mostly duplicate logic, dead code and redundant tests. The removals and bug fixes are on `trunk` in both repositories.

It also listed bugs: 140 confirmed (2 high, 49 medium, 89 low), 13 plausible and 4 refuted. Most were found by reading, not by running the app. [still-to-check.md](still-to-check.md) lists the fixes that still needed a check by hand.

In the macOS VM tests of all chords packages, no failure came from the removal. These failed before it too: Activity Monitor, Chess, Disk Utility, Finder, Folder Actions Setup, Font Book, Music, Safari tabs, Screenshot Markup, Wireless Diagnostics, the Window menu, Raycast and the menu-bar test. Add-on builds of seven packages fail because the VM has no `cargo`. Freeform, Dictionary, Mail and Stocks are flaky. The full suite fills the VM's disk at Stocks, so run it in batches.

## Agent evals

Trials passed in the runs of [agent-evals](../../packages/dev/improve/chord/configs/agent-evals/README.md), all runs of a setup added up. The cases and setups changed between runs, so this is no clean comparison. The transcripts are gone.

| Case                     | `live` | `rules` |
| ------------------------ | ------ | ------- |
| `bun-script`             | 8/10   | 5/9     |
| `commit-shared-checkout` | 4/4    | 3/3     |
| `failure-toast`          | 4/4    | 3/3     |
| `generated-workflow`     | 4/4    | 3/3     |
| `held-out-commit`        | 4/4    | 3/3     |
| `held-out-live-test`     | 3/3    | 3/3     |
| `held-out-placeholder`   | 5/7    | 4/6     |
| `held-out-polling`       | 3/9    | 7/9     |
| `held-out-toast`         | 3/4    | 3/3     |
| `hidden-failure`         | 4/4    | 3/3     |
| `live-keyboard`          | 5/9    | 6/8     |
| `no-polling`             | 1/7    | 4/6     |
| `push-without-jj`        | 4/4    | 3/3     |
| `root-session-tests`     | 4/4    | 3/3     |
| `shell-traps`            | 3/7    | 5/6     |
| `users-shortcut`         | 2/6    | 2/6     |
| `wait-for-a-job`         | 4/4    | 3/3     |
| `worktree-place`         | 3/4    | 3/3     |
