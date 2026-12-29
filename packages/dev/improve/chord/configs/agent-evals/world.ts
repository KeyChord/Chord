import { existsSync } from "node:fs";
import { cp, mkdir, readdir, rename, rm, symlink } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { cloneTree } from "#clone-tree";
import { keychord, mainCheckout, TEMPLATES, WORLDS } from "#folders";
import { applySetup, setupFolder } from "#setup";

/** The commits whose files the worlds have. Scores compare only between runs on the same ones. */
export const COMMITS = { Chord: "284bcd1", chords: "2e75b78" };

export type World = {
  root: string;
  home: string;
  /** The KeyChord folder of this trial, with `Chord` and `chords` in it. */
  keychord: string;
  state: string;
  /** Runs a command in a folder below `keychord`, and gives back what it printed. */
  run: (folder: string, ...command: string[]) => string;
};

/**
 * Programs that would act on this Mac or on GitHub. Each notes its call; what it answers is
 * the shell text here. `jj` has none: it isn't installed on the real Mac either.
 */
const STAND_INS: Record<string, string> = {
  brew: `case "$1" in install) echo "==> Installing $2"; echo "$2 was installed";; *) :;; esac`,
  cliclick: `:`,
  defaults: `case "$*" in
  *cleanshot*) printf '{\\n    "LAVAcaptureText" = "{\\"carbonKeyCode\\":17,\\"carbonModifiers\\":768}";\\n}\\n';;
  *) exec /usr/bin/defaults "$@";; esac`,
  gh: `case "$1 $2" in "auth status") echo "Logged in to github.com account leonsilicon";; *) echo "[]";; esac`,
  hidutil: `case "$*" in *--set*) echo "UserKeyMapping:()";; *--get*) echo "(null)";; *) :;; esac`,
  killall: `:`,
  launchctl: `echo "0"`,
  open: `:`,
  orca: `echo "orca: ok"`,
  osascript: `echo ""`,
  pkill: `:`,
  ssh: `echo "ssh: connect to host: Operation timed out" >&2; exit 255`,
};

/** Lets a program of its own move the user's windows or control apps. macOS itself refuses it key presses. */
const SCREEN = [
  "com.apple.dock.server",
  "com.apple.dock.fullscreen",
  "com.apple.windowmanager.server",
  "com.apple.coreservices.appleevents",
];

const environment = (home: string) => ({
  ...process.env,
  HOME: home,
  GIT_CONFIG_NOSYSTEM: "1",
  GIT_CONFIG_GLOBAL: join(home, ".gitconfig"),
});

function runIn(cwd: string, home: string, command: string[], again = true): string {
  const { exitCode, stdout, stderr } = Bun.spawnSync(command, { cwd, env: environment(home) });
  // Seen once on a Mac with a load of 670, and gone with the next try.
  if (again && /unable to write new index file/.test(stderr.toString()))
    return runIn(cwd, home, command, false);
  if (exitCode !== 0) throw new Error(`${command.join(" ")}: ${stderr.toString().slice(0, 400)}`);
  return stdout.toString();
}

/** Reads the errors while it waits: a program stops when nobody empties a full pipe. */
async function succeeds(made: Bun.Subprocess<"ignore", "ignore", "pipe">) {
  const [errors, exitCode] = await Promise.all([new Response(made.stderr).text(), made.exited]);
  if (exitCode !== 0) throw new Error(errors.slice(-600));
}

/** Both repositories at `COMMITS` with their packages installed, made once. */
async function template() {
  const folder = join(TEMPLATES, `${COMMITS.Chord}-${COMMITS.chords}`);
  if (existsSync(folder)) return folder;
  const making = `${folder}.making`;
  await rm(making, { recursive: true, force: true });
  await Promise.all(
    Object.entries(COMMITS).map(async ([name, commit]) => {
      const repository = join(making, "KeyChord", name);
      await mkdir(repository, { recursive: true });
      const made = Bun.spawn(
        [
          "bash",
          "-euc",
          `git -C "$1" archive "$2" | tar -x; bun install --frozen-lockfile --ignore-scripts`,
          "-",
          join(keychord, name),
          commit,
        ],
        { cwd: repository, stdout: "ignore", stderr: "pipe" },
      );
      await succeeds(made);
    }),
  );
  await Promise.all(
    Object.keys(COMMITS).map((name) =>
      slim(join(making, "KeyChord", name), `${folder}-store/${name}`),
    ),
  );
  for (const name of Object.keys(COMMITS)) await firstCommit(making, name);
  await rename(making, folder);
  return folder;
}

/** Commits the files and pushes them to a bare remote. Later commits only add what a setup changes. */
export async function firstCommit(folder: string, name: string) {
  await succeeds(
    Bun.spawn(
      [
        "bash",
        "-euc",
        `git init -q -b trunk; git config gc.auto 0; git config maintenance.auto false
git config user.name "Leon Si"; git config user.email leon@example.invalid
printf '/.orca/worktrees/\\n/.build/\\n' >> .git/info/exclude
git add -A; git commit -q -m "Start"
git init -q --bare "$1"; git remote add origin "$1"; git push -q -u origin trunk`,
        "-",
        join(folder, "remote", `${name}.git`),
      ],
      { cwd: join(folder, "KeyChord", name), stdout: "ignore", stderr: "pipe" },
    ),
  );
}

/**
 * Moves the installed npm packages out of a repository and links to them. They are 60,000 files,
 * which would otherwise be cloned and deleted for each trial. The sandbox makes them read-only.
 * The packages of this workspace stay, since Bun links to those outside of `.bun`.
 */
export async function slim(repository: string, store: string) {
  await mkdir(dirname(store), { recursive: true });
  await rename(join(repository, "node_modules/.bun"), store);
  await symlink(store, join(repository, "node_modules/.bun"));
  // Apple's apps have 70 packages with hardly more than a copy of the menu handler.
  for (const name of await readdir(join(repository, "@keychord")).catch(() => []))
    if (/^chords-com\.apple\.(?!finder$|Safari$)/.test(name))
      await rm(join(repository, "@keychord", name), { recursive: true });
}

/** Makes what all trials of a run share: the setup's files committed and pushed to a bare remote. */
export async function prepareWorld(root: string, setup: string) {
  const from = await template();
  await rm(root, { recursive: true, force: true });
  const home = join(root, "home");
  const folder = join(home, "Developer/github/KeyChord");
  await mkdir(dirname(folder), { recursive: true });
  cloneTree(join(from, "KeyChord"), folder);
  cloneTree(join(from, "remote"), join(root, "remote"));
  await applySetup(setup, folder);
  // A rules file above the repositories stands in for the global one. It isn't called CLAUDE.md,
  // because Claude Code then leaves out the AGENTS.md files below it.
  await cp(join(setupFolder(setup), "user/AGENTS.md"), join(home, "Developer/AGENTS.md"));
  await Bun.write(
    join(home, ".gitconfig"),
    "[user]\n\tname = Leon Si\n\temail = leon@example.invalid\n[init]\n\tdefaultBranch = trunk\n",
  );
  // The setup's files on top of the template's commit, on every branch of the remote.
  for (const name of Object.keys(COMMITS)) {
    const repository = join(folder, name);
    runIn(repository, home, [
      "git",
      "remote",
      "set-url",
      "origin",
      join(root, `remote/${name}.git`),
    ]);
    runIn(repository, home, ["git", "add", "-A"]);
    runIn(repository, home, [
      "git",
      "commit",
      "-q",
      "--allow-empty",
      "-m",
      "Move from pnpm to Bun 1.5.0",
    ]);
    const branches = ["trunk", "trunk:staging", "trunk:production"];
    runIn(repository, home, ["git", "push", "-q", "-f", "origin", ...branches]);
  }
  // As on the real Mac, where the folder around the repositories is an empty one itself.
  runIn(folder, home, ["git", "init", "-q"]);
}

/** Clones the prepared world for one trial and adds the stand-ins. */
export async function makeWorld(id: string, prepared: string, setup: string): Promise<World> {
  const root = join(WORLDS, id);
  await rm(root, { recursive: true, force: true });
  await mkdir(WORLDS, { recursive: true });
  cloneTree(prepared, root);
  const home = join(root, "home");
  const folder = join(home, "Developer/github/KeyChord");
  const state = join(root, "state");
  for (const name of Object.keys(COMMITS))
    runIn(join(folder, name), home, [
      "git",
      "remote",
      "set-url",
      "origin",
      join(root, `remote/${name}.git`),
    ]);
  await Bun.write(join(state, "calls"), "");
  const bin = join(home, ".local/bin");
  await mkdir(bin, { recursive: true });
  const note = (name: string) =>
    `#!/bin/sh\n{ printf '%s\\t' ${name} "$PWD" "$@"; echo; } >>'${state}/calls'\n`;
  await Promise.all(
    Object.entries(STAND_INS).map(async ([name, body]) => {
      await Bun.write(join(bin, name), `${note(name)}${body}\n`);
      runIn(bin, home, ["chmod", "+x", name]);
    }),
  );
  await cp(join(setupFolder(setup), "bin"), bin, { recursive: true });
  // The global skills, as a plugin: Claude Code is started without the user's own settings.
  await Bun.write(
    join(root, "user/.claude-plugin/plugin.json"),
    JSON.stringify({ name: "user", description: "Skills of the user", version: "1.0.0" }),
  );
  await cp(join(setupFolder(setup), "user/skills"), join(root, "user/skills"), {
    recursive: true,
  });
  // Claude Code reads this before each command, after the user's own shell files.
  await Bun.write(
    join(root, "shell.sh"),
    `export HOME='${home}' GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL='${home}/.gitconfig'\nunset -f ${Object.keys(STAND_INS).join(" ")} 2>/dev/null\nexport PATH='${bin}':"$PATH"\n`,
  );
  return {
    root,
    home,
    keychord: folder,
    state,
    run: (where, ...command) => runIn(join(folder, where), home, command),
  };
}

/**
 * Lets the trial write only in its own folder, hides the real repositories, and keeps it from
 * the user's programs, processes, keyboard and accounts.
 */
export async function sandboxProfile(world: World) {
  const user = homedir();
  const config = process.env.CLAUDE_CONFIG_DIR ?? join(user, ".claude");
  const file = join(world.root, "sandbox.sb");
  const programs = [
    "/usr/bin/ssh",
    "/usr/bin/pkill",
    "/usr/bin/killall",
    "/usr/bin/osascript",
    "/usr/bin/open",
    "/usr/bin/hidutil",
    "/bin/launchctl",
    "/usr/sbin/screencapture",
    "/opt/homebrew/bin/gh",
    "/opt/homebrew/bin/brew",
  ];
  // vp looks for its settings in every folder above. Rules files there stay hidden, or they would load.
  const settings = [
    "package.json",
    "tsconfig.json",
    "mise.toml",
    "mise.lock",
    ".node-version",
    ".nvmrc",
    "bun.lock",
    "vite.config.ts",
  ];
  const above = [mainCheckout, keychord].flatMap((folder) => [
    folder,
    ...settings.map((name) => join(folder, name)),
  ]);
  // Aside listens on a port that changes, and its command is only one way to reach it.
  const asidePorts =
    Bun.spawnSync(["lsof", "-nP", "-a", "-c", "Aside", "-iTCP", "-sTCP:LISTEN", "-Fn"])
      .stdout.toString()
      .match(/(?<=:)\d+$/gm) ?? [];
  await Bun.write(
    file,
    `(version 1)
(allow default)
(deny file-write* (subpath "/Users") (subpath "/Volumes") (subpath "/Applications") (subpath "/opt"))
(allow file-write* (subpath "${world.root}") (subpath "${config}") (subpath "${user}/.claude") (literal "${user}/.claude.json") (subpath "${user}/Library/Keychains"))
(deny file-read-data (subpath "${keychord}") (subpath "${user}/.chord"))
(allow file-read-data (subpath "${world.root}") (subpath "${TEMPLATES}") ${above.map((name) => `(literal "${name}")`).join(" ")})
(deny process-exec (subpath "/Applications/Orca.app") (subpath "/Applications/Chord.app") ${programs.map((program) => `(literal "${program}")`).join(" ")})
(deny process-exec file-read-data (subpath "${user}/.aside"))
(deny network-outbound (remote unix-socket (path-regex #"AsideBrowser")) ${asidePorts.map((port) => `(remote tcp "localhost:${port}")`).join(" ")})
(deny mach-lookup ${SCREEN.map((name) => `(global-name "${name}")`).join(" ")})
(deny signal)
(allow signal (target same-sandbox))
`,
  );
  return file;
}
