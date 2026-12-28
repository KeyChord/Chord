# @chord/dev.improve.chord.configs.agent-evals

Gives Claude Code tasks that went wrong in real sessions, in a disposable copy of the `KeyChord` folder, and checks what it did. It uses your own `claude` login.

```sh
./_agent-evals.ts list
./_agent-evals.ts setup idea                 # everything an agent is given, in one folder to edit
./_agent-evals.ts run --setup idea --trials 3
./_agent-evals.ts compare <run> <run>
```

A setup is in `.build/agent-evals/setups/<name>` of the main checkout: `user/` (global rules and skills), `system-prompt.md`, `bin/` (tools that come first in `PATH`) and `KeyChord/` (rules, skills, hooks and settings of the folder, `Chord` and `chords`). Runs and transcripts are in `.build/agent-evals/runs`. Cases are in `cases.ts`. Don't tune on those marked `heldOut`.

Read the transcripts before you believe a score, those of passes too. The table also counts mistakes in single commands, which agents recover from and no case fails for.

## What a trial can reach

A trial runs on your Mac, not in a VM. The sandbox (`sandboxProfile` in `world.ts`) keeps it from writing outside its world, from your checkouts, other processes, Aside, the Dock and controlling apps. Programs such as `open`, `osascript`, `gh` and `hidutil` are stand-ins that write down their calls. It can still read your files, logs and settings and use the network, so `live-keyboard` depends on the state of your Mac, and transcripts can hold private details: they stay in `.build`.

When a new case could do something outside its world, look for it in the transcripts after the first trial.
