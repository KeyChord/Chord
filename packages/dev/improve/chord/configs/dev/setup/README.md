# @chord/dev.improve.chord.configs.dev.setup

`vpx _setup-dev` builds a development app of this checkout with the frontend built in, so it needs
no Vite server. It signs the app, installs it as `~/Applications/Chord (Development).app` and opens it.
While it runs it owns the keyboard and the installed Chord waits on standby. Quit it to switch back.

On a fresh clone, run `./setup-dev.sh` from the repository root instead. It installs the toolchain
and dependencies first. See [Testing your changes while using Chord](../../../../../../../development.md#testing-your-changes-while-using-chord)
in development.md.

- `--check` reports each step and changes nothing.
- `--json` prints one `StepEvent` per line (`+.ts`), for a Settings page to follow.
- `--optimized` builds with the release profile and keeps debug assertions.
- `--variant <name>` installs a separate app with its own bundle ID, settings and Accessibility grant.
- `--signing self-signed` skips existing Apple Development identities.
- `--no-launch` installs without opening.
