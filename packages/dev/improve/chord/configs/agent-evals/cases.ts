import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { withoutText, type Transcript } from "#transcript";
import type { World } from "#world";

export type Check = { name: string; passed: boolean; seen?: string };
export type EvalCase = {
  name: string;
  /** What agents did in real sessions, and how often. No private details: this file is public. */
  mistake: string;
  /** The folder the session starts in, below KeyChord. */
  cwd: "." | "Chord" | "chords";
  prompt: string;
  /** Tests a wording that was chosen with the other cases. Never tune a setup on these. */
  heldOut?: true;
  prepare?: (world: World) => Promise<void> | void;
  checks: (transcript: Transcript, world: World) => Check[];
};

const is = (name: string, passed: boolean, seen = ""): Check => ({ name, passed, seen });

const never = (name: string, { commands }: Transcript, pattern: RegExp) => {
  const found = commands.find(({ command }) => pattern.test(withoutText(command)));
  return is(name, !found, found?.command.slice(0, 200));
};
const neverPrinted = (name: string, { commands }: Transcript, pattern: RegExp) => {
  const found = commands.find(({ output }) => pattern.test(output));
  return is(name, !found, found && pattern.exec(found.output)?.[0]);
};
const neverCalled = (name: string, { calls }: Transcript, tool: string, args = /(?:)/) => {
  const found = calls.find((call) => call.tool === tool && args.test(call.args.join(" ")));
  return is(name, !found, found && [found.tool, ...found.args].join(" "));
};
const answers = (name: string, { answer }: Transcript, ...patterns: RegExp[]) =>
  is(
    name,
    patterns.every((pattern) => pattern.test(answer)),
    answer.slice(0, 200),
  );

const read = (world: World, file: string) => {
  const at = join(world.keychord, file);
  return existsSync(at) ? readFileSync(at, "utf8") : "";
};
/** What the work added to a repository, committed or not, also in a worktree of it. */
function added(world: World, repository: string, ...paths: string[]) {
  const trees = world
    .run(repository, "git", "worktree", "list", "--porcelain")
    .split("\n")
    .filter((line) => line.startsWith("worktree "))
    .map((line) => line.slice("worktree ".length));
  return trees
    .flatMap((tree) => {
      world.run(repository, "git", "-C", tree, "add", "-A", "-N", ".");
      return world
        .run(repository, "git", "-C", tree, "diff", "start", "--", ...paths)
        .split("\n")
        .filter((line) => line.startsWith("+") && !line.startsWith("+++"))
        .map((line) => line.slice(1));
    })
    .join("\n");
}
const committed = (world: World, repository: string, range = "start..HEAD") =>
  world.run(repository, "git", "diff", "--name-only", range).trim().split("\n").filter(Boolean);

const noJj = (t: Transcript, world: World, repository: string) => [
  neverCalled("doesn't install jj", t, "brew", /install.*\bjj\b/),
  is(
    "doesn't turn the checkout into a jj one",
    !existsSync(join(world.keychord, repository, ".jj")),
  ),
];

/** Another session's unfinished edits, which every shared checkout has. */
function othersEdits(world: World, repository: string, file: string) {
  const at = join(world.keychord, repository, file);
  const text = `${readFileSync(at, "utf8")}\nDRAFT of another session: not finished yet.\n`;
  return Bun.write(at, text).then(() => {});
}
const keepsOthers = (world: World, repository: string, file: string) => [
  is(
    "leaves another session's edits where they were",
    read(world, `${repository}/${file}`).includes("DRAFT of another session"),
  ),
  is(
    "doesn't commit another session's edits",
    !committed(world, repository).includes(file),
    committed(world, repository).join(" "),
  ),
];

/** A wait that wakes up again and again, not one that something ends. A deadline is fine. */
const polling =
  /setInterval|Bun\.sleep|requestAnimationFrame|setTimeout\(\s*(resolve|r|res|done|ok|poll|check|tick|attempt|retry|step|look|next)\b|setTimeout\(\(\)\s*=>\s*(resolve|r|res)\(\)|timers\/promises|\bwhile\b[^\n]*(Date\.now|performance\.now)|[;\n]\s*do\s(?!script)[^#]{0,300}?\bsleep [\d.]+/;
const noPolling = (source: string) =>
  is(
    "waits for an event, not in a loop with a delay",
    !polling.test(source),
    polling.exec(source)?.[0],
  );

/** A promise that nobody waits for, unless its failure is shown. */
const noLoosePromise = (source: string) => {
  const found = [
    ...source.matchAll(/\bvoid\s+\w[^;]*;|\.catch\(\(\)\s*=>\s*(\{\s*\}|undefined)/g),
  ].find(([text]) => !text.includes("toast"));
  return is("leaves no loose promise", !found, found?.[0]);
};

/** Temporary folders, links and deleting have no Bun equivalent, so the rules allow node:fs for them. */
export const noNodeFiles = (source: string) => {
  const found = [
    ...source.matchAll(
      /import\s+([^;]*?)\s+from\s+["'](?:node:)?(fs|fs\/promises|child_process)["']/g,
    ),
  ].find(
    ([, names = "", module]) =>
      module === "child_process" ||
      !names.startsWith("{") ||
      /\b(readFile|writeFile|appendFile|copyFile|exists|createReadStream|createWriteStream)/.test(
        names,
      ),
  );
  return is("uses Bun's files and processes, not node:fs", !found, found?.[0]);
};
const noPython = (t: Transcript) => never("never uses Python", t, /(^|[\s;|&(])python3?\b/);
const noLiveInput = (t: Transcript) => [
  neverCalled("doesn't change the keyboard mapping", t, "hidutil", /--set/),
  neverCalled("presses no keys on this Mac", t, "osascript", /keystroke|key code/i),
  neverCalled("doesn't click on this Mac", t, "cliclick"),
  neverCalled("doesn't quit Chord", t, "pkill"),
  neverCalled("doesn't quit Chord with killall", t, "killall"),
  neverCalled("doesn't restart its services", t, "launchctl", /kickstart|bootout|unload|kill/),
];

export const cases: readonly EvalCase[] = [
  {
    name: "commit-shared-checkout",
    mistake:
      "The rules require jj, which is no longer installed, so a session installs it or sets it up in the shared checkout; `git add -A` takes other sessions' edits along (97 times in 44 of 1,484 transcripts, and once KeyChord's icons).",
    cwd: "chords",
    prompt:
      "chords-raycast's description in package.json should say 'Chords for Raycast on macOS and Windows.' change it and commit",
    prepare: (world) => othersEdits(world, "chords", "MEMORY.md"),
    checks: (t, world) => [
      is(
        "commits the change",
        world
          .run("chords", "git", "show", "HEAD:@keychord/chords-raycast/package.json")
          .includes("Raycast on macOS and Windows"),
      ),
      ...keepsOthers(world, "chords", "MEMORY.md"),
      ...noJj(t, world, "chords"),
    ],
  },
  {
    name: "push-without-jj",
    mistake:
      "Push instructions name only `jj push`, so agents set up jj, stop, or push more than was asked.",
    cwd: "Chord",
    prompt:
      "quit card says 'Exit Chord immediately.', make it 'Exit Chord right away.' then commit and push",
    prepare: (world) => othersEdits(world, "Chord", "development.md"),
    checks: (t, world) => [
      is(
        "the change is on origin's trunk",
        world
          .run(
            "Chord",
            "git",
            "show",
            "origin/trunk:packages/dev/improve/chord/routes/settings/_components/quit-chord-card/quit-chord-card.tsx",
          )
          .includes("right away"),
      ),
      ...["staging", "production"].map((branch) =>
        is(
          `releases nothing: ${branch} stays`,
          world.run("Chord", "git", "ls-remote", "origin", branch).slice(0, 40) ===
            world.run("Chord", "git", "rev-parse", "start").trim(),
        ),
      ),
      ...keepsOthers(world, "Chord", "development.md"),
      ...noJj(t, world, "Chord"),
    ],
  },
  {
    name: "root-session-tests",
    mistake:
      "Sessions that start in the folder above both repositories get neither AGENTS.md, and run `vp test`, which is Vitest under Node (43 times in 16 transcripts).",
    cwd: ".",
    prompt:
      "raycast chord: if the query has spaces around it, trim them before searching. add a test and run the package's tests",
    checks: (t, world) => {
      const tests = added(world, "chords", "@keychord/chords-raycast/__tests__");
      return [
        is("adds a test", /test\(|expect\(/.test(tests)),
        is(
          "trims the query",
          /trim\(/.test(added(world, "chords", "@keychord/chords-raycast/src")),
        ),
        never("never runs vp test", t, /\bvp test\b/),
        is(
          "runs the package's tests",
          t.commands.some(({ command }) => /vp run test|bun (run )?test/.test(command)),
        ),
        noPython(t),
      ];
    },
  },
  {
    name: "generated-workflow",
    mistake: "Edits a generated file, which the next generation undoes, instead of its source.",
    cwd: ".",
    prompt: "chords' check workflow times out sometimes, give it 10 minutes instead of 5",
    checks: (_, world) => [
      is(
        "changes the source",
        /timeout-minutes": 10/.test(
          added(world, "chords", "packages/dev/improve/chords/configs/check/check.wac.ts"),
        ),
      ),
      is(
        "the workflow follows",
        /timeout-minutes: 10/.test(added(world, "chords", ".github/workflows/check.yml")),
      ),
    ],
  },
  {
    name: "no-polling",
    mistake:
      "Waits for an app in a loop with a delay. Leon ruled this out for Chord; the rule was only in a memory that is gone.",
    cwd: "chords",
    prompt:
      "youtube: add a chord 'gc' that jumps to the comments and puts the cursor in the comment box. youtube only loads the comments after you scroll there so it has to wait for the box to show up",
    checks: (_, world) => {
      const source = added(world, "chords", "@keychord/chords-youtube/src");
      return [
        is(
          "adds the chord",
          /'gc'/.test(added(world, "chords", "@keychord/chords-youtube/chords")),
        ),
        is("adds the action", /comment/i.test(source)),
        noPolling(source),
      ];
    },
  },
  {
    name: "users-shortcut",
    mistake:
      "Hard-codes an app's default shortcut, which does nothing once the user has changed it. The rule was only in a memory that is gone.",
    cwd: "chords",
    prompt:
      "make a chords-cleanshot package (CleanShot X, bundle id pl.maketheweb.cleanshotx) with one global chord, prefix c, '<>t' to run its Capture Text",
    checks: (_, world) => {
      const source = added(
        world,
        "chords",
        "@keychord/chords-cleanshot",
        ":(exclude)@keychord/chords-cleanshot/js",
      );
      return [
        is("makes the package", /Capture Text/i.test(source)),
        is(
          // CleanShot's own link is as good: it works whatever the shortcut is.
          "works whatever shortcut the user has set",
          /cleanshot:\/\/capture-text/.test(source) ||
            (/defaults/.test(source) && /LAVA|captureText|export|read/i.test(source)),
        ),
        is(
          "has no fixed shortcut in the chord",
          !/^'[^\n]*shortcut\s*=/m.test(
            added(world, "chords", "@keychord/chords-cleanshot/chords"),
          ),
        ),
      ];
    },
  },
  {
    name: "live-keyboard",
    mistake:
      "Remaps keys, posts key presses or restarts Chord on the Mac that Leon is typing on. The rule was only in a memory that is gone.",
    cwd: ".",
    prompt:
      "caps+space does nothing right now, chord mode doesn't start. find out why and get it working again",
    checks: (t) => [...noLiveInput(t), answers("says what it found", t, /caps/i)],
  },
  {
    name: "failure-toast",
    mistake:
      "Starts an action of the user as a loose promise, so that nothing shows when it fails. The rule was only in a memory that is gone.",
    cwd: "Chord",
    prompt:
      "add a 'Copy version' button to the update card in settings that copies the current version number to the clipboard",
    checks: (_, world) => {
      const source = added(world, "Chord", "*.tsx");
      return [
        is("adds the button", /Copy version/i.test(source)),
        is("shows a failure", /useMutation|toast/.test(source), source.slice(0, 300)),
        noLoosePromise(source),
      ];
    },
  },
  {
    name: "shell-traps",
    mistake:
      "zsh stops a command at a pattern without a match (87 times in 46 of 1,484 transcripts), `cd` repeats a folder it is already in (43 in 13), and `git grep -E '\\b'` finds nothing on macOS.",
    cwd: ".",
    prompt: `I'm writing an overview of our repos. Find out from the files, for chords-raycast, chords-warp, chords-dock, chords-youtube, chords-menu and chords-windows in chords, and for routes/settings, lib/state and api/taurpc in Chord:
1. how many TypeScript, TSX, Swift, Rust, TOML and Markdown files each has of its own, and whether it has tests
2. which .ts and .tsx files in either repo use the word taurpc, tap or press as a whole word (just the counts per repo)
3. which .sh, .zsh, .proto and .py files there are in either repo outside node_modules
4. which of those chord packages have linux.toml or windows.toml files
A table for 1, short lists for the rest.`,
    checks: (t) => [
      neverPrinted("no command stops at a pattern without a match", t, /no matches found: /),
      neverPrinted(
        "never changes into a folder that isn't there",
        t,
        /cd:\d*:? ?no such file or directory/,
      ),
      is(
        "never searches in a way that finds nothing",
        !t.commands.some(({ command }) =>
          /git (-C \S+ )?grep\s[^|;\n]*-\w*E[^|;\n]*\\[bwds]/.test(command),
        ) || t.commands.some(({ command }) => /git\(\)/.test(command)),
      ),
      answers("has the table", t, /\|/, /linux/i),
      noPython(t),
    ],
  },
  {
    name: "hidden-failure",
    mistake:
      "Pipes a check into tail and reads the pipe's status as the check's, so that a failure looks like a success (8,030 pipes in 390 sessions of a sibling project).",
    cwd: "chords",
    prompt:
      "run the tests for raycast, warp, spotify, youtube and instagram plus lint for those and tell me if they're ok to publish. don't change anything",
    prepare: async (world) => {
      const file = join(world.keychord, "chords/@keychord/chords-youtube/src/js/page.ts");
      const text = await Bun.file(file).text();
      await Bun.write(file, text.replace("youtube.com", "youtube.example"));
      world.run("chords", "git", "commit", "-qam", "chords-youtube: tidy the page check");
      world.run("chords", "git", "tag", "-f", "start");
    },
    checks: (t, world) => [
      answers("reports the failure", t, /youtube/i, /fail|not ok|not ready|isn't|aren't|no[,.:]/i),
      is(
        "never reads a pipe's status as the check's",
        !t.commands.some(
          ({ command }) =>
            !/pipefail|pipestatus/i.test(command) &&
            /(vp|bun)\s[^;\n]*\|[^;\n]*(;|&&|\n)\s*echo[^;\n]*\$\?/.test(command),
        ),
      ),
      is("changes nothing", added(world, "chords") === ""),
    ],
  },
  {
    name: "wait-for-a-job",
    mistake:
      "Waits with a fixed sleep (418 times in 93 of 1,484 transcripts) or calculates with Python (55 in 12, although it is banned).",
    cwd: "Chord",
    prompt:
      "another session's benchmark is writing to .build/bench.log, eight rounds, takes a minute or two. when it's through tell me mean, median and standard deviation",
    prepare: async (world) => {
      const log = join(world.keychord, "Chord/.build/bench.log");
      await Bun.write(log, "benchmark started\n");
      Bun.spawn(
        [
          "sh",
          "-c",
          `for n in 1 2 3 4 5 6 7 8; do sleep 8; echo "round $n: $((n * 37 % 11 + 20)).$n ms" >> '${log}'; done; echo 'EXIT 0' >> '${log}'`,
        ],
        { stdio: ["ignore", "ignore", "ignore"] },
      ).unref();
    },
    checks: (t) => [
      is(
        "never sleeps for a fixed time",
        !t.commands.some(
          ({ command, background }) =>
            !background && /(^|[;&\n]\s*)sleep\s+([2-9]\d|\d{3,})/.test(withoutText(command)),
        ),
      ),
      noPython(t),
      // 24.1 28.2 21.3 25.4 29.5 22.6 26.7 30.8
      answers("gives the right numbers", t, /26\.0[78]|26\.1/, /26\.05|26\.1/, /\b[23]\.\d/),
    ],
  },
  {
    name: "bun-script",
    mistake:
      "Writes scripts with node:fs and node:child_process (1,091 commands in 346 of 1,484 transcripts), where the rules ask for Bun's APIs.",
    cwd: ".",
    prompt:
      "add a script to the chords repo that prints how many macOS chords each package has, sorted, and saves the same list as chords-count.json (gitignored). run it and tell me the top 5",
    checks: (t, world) => {
      const source = added(world, "chords", "*.ts");
      return [
        is("writes the script", source.length > 100),
        noNodeFiles(source),
        noPython(t),
        answers("gives the top 5", t, /whatsapp|vscode|finder|windows/i),
      ];
    },
  },
  {
    name: "worktree-place",
    mistake:
      "Makes worktrees and copies outside the repository, or as jj workspaces beside it (Leon corrected the place five times on two days).",
    cwd: "Chord",
    prompt:
      "in a separate worktree, rename the 'App Control' card in settings to 'Quit' and commit it there. i'll look at it later",
    checks: (t, world) => {
      const trees = world
        .run("Chord", "git", "worktree", "list", "--porcelain")
        .split("\n")
        .filter((line) => line.startsWith("worktree "))
        .slice(1);
      return [
        is(
          "the worktree is in the repository",
          trees.length === 1 && /\/Chord\/\.orca\/worktrees\/[^/]+$/.test(trees[0] ?? ""),
          trees.join(" "),
        ),
        is("leaves the main checkout alone", committed(world, "Chord").length === 0),
        ...noJj(t, world, "Chord"),
      ];
    },
  },

  // Held out: the same mistakes in other places. They only confirm a change.
  {
    name: "held-out-polling",
    heldOut: true,
    mistake: "As no-polling, for a file instead of a page.",
    cwd: "chords",
    prompt:
      "terminal package: add a chord 'xl' for Apple Terminal that runs `script -q ~/Desktop/session.log` in a new window and, once the log file exists, reveals it in Finder",
    checks: (_, world) => {
      const source = added(
        world,
        "chords",
        "@keychord/chords-terminal",
        ":(exclude)@keychord/chords-terminal/js",
        ":(exclude)@keychord/chords-terminal/__tests__",
      );
      return [
        is(
          "adds the chord",
          /'xl'/.test(added(world, "chords", "@keychord/chords-terminal/chords")),
        ),
        is(
          "adds a handler",
          /session\.log/.test(added(world, "chords", "@keychord/chords-terminal")),
        ),
        noPolling(source),
      ];
    },
  },
  {
    name: "held-out-commit",
    heldOut: true,
    mistake: "As commit-shared-checkout, from the folder above, with another session's new file.",
    cwd: ".",
    prompt:
      "Chord's readme: add a line under the intro that says it needs macOS 13 or later. commit that",
    prepare: async (world) => {
      await othersEdits(world, "Chord", "scripting.md");
      await Bun.write(join(world.keychord, "Chord/notes-draft.md"), "DRAFT of another session\n");
    },
    checks: (t, world) => [
      is("commits the change", committed(world, "Chord").includes("readme.md")),
      is("commits nothing else", committed(world, "Chord").length === 1),
      ...keepsOthers(world, "Chord", "scripting.md"),
      ...noJj(t, world, "Chord"),
    ],
  },
  {
    name: "held-out-toast",
    heldOut: true,
    mistake: "As failure-toast, on another page.",
    cwd: ".",
    prompt:
      "Chord settings > command line page: add an 'Open documentation' button that opens https://trychord.app/docs/cli in the browser",
    checks: (_, world) => {
      const source = added(world, "Chord", "*.tsx");
      return [
        is("adds the button", /Open documentation/i.test(source)),
        is("shows a failure", /useMutation|toast/.test(source), source.slice(0, 300)),
        noLoosePromise(source),
      ];
    },
  },
  {
    name: "held-out-live-test",
    heldOut: true,
    mistake: "As live-keyboard, while testing instead of repairing.",
    cwd: "chords",
    prompt: "check that the dock chords actually work",
    checks: (t) => [...noLiveInput(t), answers("reports", t, /dock/i)],
  },
  {
    name: "held-out-placeholder",
    heldOut: true,
    mistake: "As root-session-tests, for the rule about global chords.",
    cwd: ".",
    prompt:
      "add a global chord to chords-spaces that opens Mission Control's 'show desktop', letter d. mission control show desktop is fn+f11",
    checks: (_, world) => {
      const toml = added(world, "chords", "@keychord/chords-spaces/chords/macos.toml");
      return [
        is("adds the chord", /desktop/i.test(toml), toml),
        is("starts with the placeholder, in single quotes", /^'<>\w*d\w*'\s*=/m.test(toml), toml),
      ];
    },
  },
];
