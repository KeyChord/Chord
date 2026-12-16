# Instant Mode

Every chord starts with the Leader (Caps Lock by default). Leader + Push (Caps Lock +
Space) starts an ordinary chord: keys buffer while Space is held and run when it comes
up. Leader + the Instant Mode key (Caps Lock + Right Command by default) starts one in
Instant Mode. Pressing the Instant Mode key during an ordinary chord switches it to
Instant Mode as well. There is no other way to start a chord: a single "Chord key"
with no Leader, and starting with Command + Space alone, are gone, and a saved binding
without a Leader falls back to Caps Lock + Space.

Once the Instant Mode key is in, it takes over from Push. The chord lasts while it is
held, and lifting it ends the chord (`SessionKeys::push`, `PhysicalKeyboard::push`).
While it is held:

- Each fresh key runs at once, after the locked keys if there are any. It does not
  stay in the buffer, and autorepeat does not repeat it.
- On its own only the first key locks, and only a global one: a symbol, or a digit
  other than `0` (not a quote or backtick, which start quotes). `-` locks, so `-`, `a`,
  `b` runs `-a` and `-b`. A letter locks nothing and runs alone.
- Holding Space buffers keys instead. Releasing Space runs them after the lock
  (`-`, hold Space, `ab`, release Space runs `-ab`), the lock stays, and the chord goes
  on.
- Lifting the Instant Mode key while Space is held gives the chord back to Space:
  keys buffer, and releasing Space runs them and ends the chord.
- Pressing the Instant Mode key again before that locks everything typed (relock).
  `-r` with Space held, lift and press Command again, then `=` and `-` run `-r=` and
  `-r-`, which suits repeated actions such as resizing.
- When Caps Lock + Space starts the chord and the Instant Mode key comes in later,
  what was typed keeps only its first key locked, if that is global, and the rest stays
  buffered while Space is held.

The Instant Mode key is chosen under Settings → General → Keyboard Shortcuts and
stored as `instantModeModifier`: a modifier on either side (`meta`, `shift`, `alt`,
`control`) or one side of it (`meta-right`, `shift-left`, ...). It defaults to Right
Command on macOS and Right Ctrl elsewhere (Windows reserves Win+L), so the left side
keeps its ordinary shortcuts. Chord reads it when it changes and when a chord begins.
It takes over only when it is neither Leader nor Push. Holding any other modifier
with it, the other side of a one-sided key included, is another combination and runs
nothing. Unless Shift is the Instant Mode key, Shift keeps its block behavior.
Media-key actions leave the held Instant Mode key out of the modifiers they add from
the keyboard.

`ChordInputState.blocks` holds the lock. `instant_mode` is `Some(true)` while keys run
at once, `Some(false)` while Space buffers them, and `None` outside Instant Mode; the
Hint Panel hides the locked columns while it is `Some(true)`. Escape clears the input
and the lock and the chord goes on, Backspace removes buffered keys first and then the
lock as a whole, and Tab keeps its escape role. A run that fails leaves Instant Mode as it was. Macro and escape expansion
edits only the buffered keys, so it cannot rewrite the lock.

Caps Lock + Command needs Caps held physically: a timed tap or a Caps Lock toggle
starts only Caps Lock + Space. Unlike Caps Lock + Space it has no Secure Input
fallback, so it does nothing while Secure Input is on.

## Reproducible cloud checks

From the repository root, with its pinned Rust and Bun versions:

```sh
cargo test --locked --manifest-path apps/chord-tauri/src-tauri/tests/instant-mode/Cargo.toml
bun test ./packages/dev/improve/chord/routes/chords/index
bun apps/chord-tauri/_build.ts
```

The portable Rust target drives synthetic key-down, repeat and key-up events through
the production capture state, controller and chord input manager. It checks every
supported Leader and Push pair, changing bindings during a chord, and interactions
with quote editing and Instant Mode. The harness simulates the app services, action
execution and panel. The normal full Rust test command still needs to run on a
configured development machine:

```sh
cargo test --manifest-path apps/chord-tauri/src-tauri/Cargo.toml --lib
```

## Native desktop verification still pending

Run only in an existing authorized Chord development environment. Do not change
Accessibility, Input Monitoring, Secure Input, signing identities or other system
permissions for this checklist. If the authorized app/runtime is unavailable,
leave these checks pending. Follow the repository's existing development setup
for the matching sibling rbun checkout and use the normal launcher:

```sh
bun install --frozen-lockfile
vpx _dev
```

Use an isolated development profile and load `tests/instant-mode/fixture` (relative
to `apps/chord-tauri/src-tauri`) as its local chord package. These fixture actions
only append markers to `/tmp/chord-leon562-native.log`; `-` is deliberately a
runnable sentinel named `UNEXPECTED_PREFIX`. Avoid conflicting installed `-`
bindings in that profile. Focus Finder for the local regression case. Start a fresh
fixture log before each scenario, and inspect it with:

```sh
: > /tmp/chord-leon562-native.log
tail -f /tmp/chord-leon562-native.log
```

The Instant Mode key is Right Command. Perform the physical key presses manually;
this task has not done so.

1. **Caps + Command:** hold Caps Lock, press and hold Right Command, release Caps
   Lock. Type `-`: the log stays empty. Press and hold `a`: one `-a` marker must
   appear before releasing `a`. Tap `a` twice more, then `b`: expect exactly `-a`,
   `-a`, `-a`, `-b`. Release Right Command: the chord ends. No `UNEXPECTED_PREFIX`.
2. **Letters and Spotlight:** start with Caps + Command and tap `a`: expect `a` alone.
   Hold Space, type `bc`, release Space: expect `bc`, and Spotlight must not open.
   Left Command + Space outside a chord still opens Spotlight.
3. **Buffer with Space:** Caps + Command, `-`, hold Space, type `ab`, release Space:
   expect `-ab`. Then tap `c` with Command still held: expect `-c`.
4. **Command during Caps + Space:** Caps + Space, type `-wm`, press Right Command,
   release Space: expect `-wm`. Tap `a`: expect `-a` (only `-` locks). Release Right
   Command: the chord ends.
5. **Relock:** Caps + Command, hold Space, type `-r`, lift Right Command and press it
   again with Space still held, release Space, then tap `=` and `-`: expect `-r=` and
   `-r-`.
6. **Hand back to Space:** Caps + Command, hold Space, type `-ab`, lift Right Command:
   no marker, Chord mode stays. Release Space: expect `-ab`, and the chord ends.
7. **Cancellation:** with a lock and buffered keys, Backspace removes buffered keys,
   then the lock as a whole. Esc clears the input and the lock; Chord mode stays until
   Right Command comes up.
8. **Other modes and modifiers:** in Finder, Caps + Space, type `g`, hold Shift and
   type `d`, release Shift, type `e`, release Space: expect `gde`. Check ordinary
   chords, `0` commands, numeric repeats, quote insertion, Tab escapes, and Ctrl/Alt/
   Left Command/Fn combinations with Right Command held: none may run an instant
   action.
9. **Hint Panel:** in both floating and sidebar layouts, see "Instant Mode" while keys
   run at once and "Buffering" while Space is held; the locked columns are hidden in
   Instant Mode. Confirm no clipping or stale panel after rapid cycles.

Record OS, layout, app identity, fixture markers, keyboard/UI observations and
pass/fail per scenario. Synthetic test success is not native verification.
