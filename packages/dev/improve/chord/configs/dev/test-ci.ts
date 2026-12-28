/* oxlint-disable no-console -- a command prints its results */
/**
 * Runs chosen tests of the code as it is in this checkout on GitHub's runners, for when the Mac
 * is overloaded. Each repository's `_test-ci.ts` says which suites it has.
 *
 * It needs no installed dependencies, so that it works in a fresh worktree. Chord, chords and rbun
 * hold the same copy of this file; its tests are in Chord.
 */
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative, resolve } from "node:path";
import { parseArgs } from "node:util";

export type Suite = {
  /** The label of a standard GitHub runner, as in the workflow's job of the same name. */
  runner: "ubuntu-latest" | "macos-15" | "xcode-27";
  minutes: number;
  description: string;
  /** Whether it can only run as a whole. */
  whole?: boolean;
};

export type TestCiConfig = {
  repository: string;
  /** The workflow's file name. It is always started as it is on the default branch. */
  workflow: string;
  defaultBranch: string;
  /** How to call the command from the repository's root. */
  command: string;
  /** By the name of their job in the workflow. */
  suites: Record<string, Suite>;
  /** The suite that a test belongs to, if its name says so. */
  suiteOf: (test: string) => string | undefined;
};

export type Snapshot = {
  base: string;
  commit: string;
  tree: string;
  /** Lines of `git diff --name-status` against `base`. */
  changes: string[];
  untracked: string[];
  dirtySubmodules: string[];
};

export type Selection = { suites: string[]; tests: string[] };

type Finding = { file: string; line?: number; kind: string };
type Job = { name: string; status: string; conclusion: string | null };
type Run = { status: string; conclusion: string | null; url: string; jobs: Job[] };

const BRANCH_PREFIX = "test-ci/";
const DEFAULT_TIMEOUT_MINUTES = 60;
const START_TIMEOUT_MS = 3 * 60_000;
const POLL_MS = 10_000;

class UsageError extends Error {}

async function run(
  command: string[],
  { cwd, env, input }: { cwd?: string; env?: Record<string, string>; input?: string } = {},
): Promise<string> {
  const child = Bun.spawn(command, {
    cwd,
    // Without optional locks, reading the state of a checkout never writes to its index.
    env: { ...process.env, GIT_OPTIONAL_LOCKS: "0", ...env },
    stdin: input === undefined ? "ignore" : new Blob([input]),
    stdout: "pipe",
    stderr: "pipe",
  });
  const [stdout, stderr, status] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ]);
  if (status !== 0) {
    throw new Error(`${command.slice(0, 3).join(" ")} exited ${status}: ${stderr.trim()}`);
  }
  return stdout;
}

const lines = (text: string) => text.split("\n").filter(Boolean);

/**
 * Writes the tracked files, as they are on disk, into one commit on top of the last commit that
 * is on GitHub. Unpushed commits are folded into it, so their messages and intermediate states
 * stay private. The working copy, index, stash and branch are not touched: it uses a copy of the
 * index, and the commit is on no branch.
 */
export async function takeSnapshot(
  root: string,
  defaultBranch: string,
  add: string[] = [],
): Promise<Snapshot> {
  const git = (args: string[], env?: Record<string, string>) =>
    run(["git", "-c", "core.quotepath=off", ...args], { cwd: root, env });
  const base = (await git(["merge-base", "HEAD", `refs/remotes/origin/${defaultBranch}`])).trim();
  const directory = mkdtempSync(join(tmpdir(), "test-ci-"));
  try {
    const index = join(directory, "index");
    const realIndex = resolve(root, (await git(["rev-parse", "--git-path", "index"])).trim());
    await Bun.write(index, Bun.file(realIndex));
    const env = { GIT_INDEX_FILE: index };
    await git(["add", "--update", "--", ":/"], env);
    // Fails for an ignored file, which must not be sent.
    if (add.length > 0) await git(["add", "--", ...add], env);
    const tree = (await git(["write-tree"], env)).trim();
    const message = "Snapshot of a checkout, to test it on CI\n\n[skip ci]\n";
    const commit = (await git(["commit-tree", tree, "-p", base, "-m", message])).trim();
    const status = lines(await git(["status", "--porcelain=v2", "--untracked-files=no"]));
    return {
      base,
      commit,
      tree,
      changes: lines(await git(["diff", "--no-renames", "--name-status", base, commit])),
      untracked: lines(await git(["ls-files", "--others", "--exclude-standard"], env)),
      dirtySubmodules: status
        .map((line) => line.match(/^1 \S\S S.(?:M.|.U) (?:\S+ ){5}(.+)$/)?.[1])
        .filter((path) => path !== undefined),
    };
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

const SECRET_FILES =
  /(?:^|\/)(?:\.env(?!\.(?:example|sample|template)$)(?:\.[^/]*)?|\.netrc|\.npmrc|\.pypirc|id_(?:rsa|dsa|ecdsa|ed25519)|credentials(?:\.json)?|[^/]*\.(?:pem|p8|p12|pfx|key|keystore|jks|mobileprovision|provisionprofile|keychain(?:-db)?))$/i;

const SECRETS: [kind: string, pattern: RegExp][] = [
  ["private key", /-----BEGIN [A-Z ]*PRIVATE KEY/],
  ["AWS key", /\b(?:AKIA|ASIA)[0-9A-Z]{16}\b/],
  ["GitHub token", /\b(?:gh[oprsu]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,})/],
  ["GitLab token", /\bglpat-[\w-]{20,}/],
  ["API key", /\bsk-[A-Za-z0-9_-]{20,}/],
  ["Stripe key", /\b(?:sk|rk)_live_[A-Za-z0-9]{16,}/],
  ["Slack token", /\bxox[abeoprs]-[\w-]{10,}|hooks\.slack\.com\/services\/T\w+/],
  ["Google key", /\bAIza[\w-]{35}|\bya29\.[\w-]{20,}/],
  ["npm token", /\bnpm_[A-Za-z0-9]{36}/],
  ["JSON web token", /\beyJ[\w-]{10,}\.eyJ[\w-]{10,}\.[\w-]{10,}/],
  ["password in a URL", /\b[a-z][a-z0-9+.-]*:\/\/[^\s/:@"'`$<{]+:[^\s/@"'`$<{]{3,}@/i],
  [
    "value of a secret",
    /(?:secret|token|passw(?:or)?d|passphrase|api[_-]?key|private[_-]?key|credential)\w*["']?\s*[:=]\s*["'`]?(?=[\w+/=.-]*\d)(?=[\w+/=.-]*[A-Za-z])[\w+/=-][\w+/=.-]{19,}/i,
  ],
];

/** What looks like a secret in the lines that a diff of `git diff --text -U0` adds. */
export function findSecrets(diff: string): Finding[] {
  const findings: Finding[] = [];
  let file = "";
  let line = 0;
  let inHunk = false;
  for (const text of diff.split("\n")) {
    if (text.startsWith("diff --git ")) {
      inHunk = false;
    } else if (!inHunk && text.startsWith("+++ ")) {
      file = text.slice(4).replace(/^b\//, "").replace(/\t$/, "");
      if (SECRET_FILES.test(file)) findings.push({ file, kind: "file that usually holds secrets" });
    } else if (text.startsWith("@@ ")) {
      inHunk = true;
      line = Number(text.match(/\+(\d+)/)?.[1]);
    } else if (inHunk && text.startsWith("+")) {
      const kind = SECRETS.find(([, pattern]) => pattern.test(text.slice(1)))?.[0];
      if (kind) findings.push({ file, line, kind });
      line += 1;
    }
  }
  return findings;
}

/** Not every macOS label says so, and GitHub bills Leon for all of them in a private repository. */
export const isMac = (suite: Suite) => suite.runner !== "ubuntu-latest";

const runnerName = (suite: Suite) => `${suite.runner} (${isMac(suite) ? "macOS" : "Linux"})`;

/** Ties an approval to the code and tests that were shown: with others, the digest differs. */
export function approvalId(nonce: string, snapshot: Snapshot, selection: Selection): string {
  const content = JSON.stringify([nonce, snapshot.base, snapshot.tree, selection]);
  return `${nonce}-${new Bun.CryptoHasher("sha256").update(content).digest("hex").slice(0, 12)}`;
}

export function selectTests(config: TestCiConfig, suites: string[], tests: string[]): Selection {
  const known = Object.keys(config.suites);
  const unknown = suites.find((suite) => !known.includes(suite));
  if (unknown) throw new UsageError(`no suite ${unknown}; there are ${known.join(", ")}`);
  const bad = tests.find((test) => test.startsWith("-") || /[\r\n]/.test(test));
  if (bad) throw new UsageError(`${JSON.stringify(bad)} cannot be the name of a test`);
  if (tests.length === 0)
    return { suites: suites.length > 0 ? [...new Set(suites)] : known, tests };
  const chosen = new Set(suites.length > 0 ? suites : tests.map((test) => config.suiteOf(test)));
  const [suite] = chosen;
  if (chosen.size !== 1 || suite === undefined) {
    throw new UsageError(`name one suite for these tests with --suite: ${known.join(", ")}`);
  }
  if (config.suites[suite]!.whole)
    throw new UsageError(`${suite} runs only as a whole, without tests`);
  return { suites: [suite], tests };
}

/** Cuts the failed tests and their messages out of the log that `gh run view --log-failed` prints. */
export function extractFailures(log: string): string {
  const jobs = new Map<string, string[]>();
  for (const raw of log.split("\n")) {
    const [job, , ...rest] = raw.split("\t");
    if (!job || rest.length === 0) continue;
    const text = Bun.stripANSI(rest.join("\t"))
      .replace(/^\uFEFF?\d{4}-\d\d-\d\dT[\d:.]+Z ?/, "")
      .trimEnd();
    if (!jobs.has(job)) jobs.set(job, []);
    jobs.get(job)!.push(text);
  }
  return [...jobs]
    .map(([job, log]) => {
      const failures = [...bunFailures(log), ...cargoFailures(log)];
      const found =
        failures.length > 0 ? failures : ["No failed test in the log. It ends:", ...log.slice(-60)];
      return [`== ${job}`, ...found].join("\n");
    })
    .join("\n\n");
}

/** Bun prints the message above the `(fail)` line, below the previous test or the file's name. */
function bunFailures(log: string[]): string[] {
  const boundary = /^\((?:pass|fail|skip|todo)\) |\.test\.[jt]sx?:$|^##\[(?:end)?group\]/;
  return log.flatMap((text, index) => {
    if (!text.startsWith("(fail) ")) return [];
    let start = index;
    while (start > 0 && index - start < 40 && !boundary.test(log[start - 1]!)) start -= 1;
    const file = log.slice(0, index).findLast((line) => /\.test\.[jt]sx?:$/.test(line));
    return [
      `${file?.replace("##[group]", "") ?? ""} ${text}`.trim(),
      ...log.slice(start, index).filter(Boolean),
      "",
    ];
  });
}

/** Cargo prints the message of each failed test below `---- name stdout ----`. */
function cargoFailures(log: string[]): string[] {
  const failures: string[] = [];
  let inFailure = false;
  for (const text of log) {
    if (/^---- .+ ----$/.test(text)) inFailure = true;
    else if (/^(?:failures:|test result:|successes:)/.test(text)) inFailure = false;
    if (inFailure) failures.push(text);
  }
  return failures;
}

function describePlan(
  config: TestCiConfig,
  { suites, tests }: Selection,
  snapshot: Snapshot,
  visibility: string,
): string {
  const list = (title: string, entries: string[]) =>
    entries.length > 0 ? [`${title}:`, ...entries.map((entry) => `  ${entry}`)] : [];
  const used = suites.map((name) => config.suites[name]!);
  const isPublic = visibility === "PUBLIC";
  return [
    `Tests: ${tests.length > 0 ? tests.join(", ") : "all"}, in`,
    ...suites.map((name) => {
      const suite = config.suites[name]!;
      return `  ${name}: ${suite.description}, on ${runnerName(suite)}, about ${suite.minutes} min`;
    }),
    `Time: about ${Math.max(...used.map((suite) => suite.minutes))} min, plus waiting for a runner`,
    `Runners: GitHub's standard ${[...new Set(used.map(runnerName))].join(" and ")}`,
    `Sent to: a temporary branch of github.com/${config.repository}, deleted after the run`,
    isPublic
      ? "PUBLIC: anyone can see the code that is sent and the logs, and may keep them after the deletion"
      : `Visibility of the repository: ${visibility}`,
    `Code: ${snapshot.base.slice(0, 9)}, which is on GitHub, and one commit with every difference from it`,
    ...(snapshot.changes.length > 0
      ? list("Changed files that are sent", snapshot.changes)
      : ["No file differs"]),
    ...list("NOT sent, because they are untracked (--add <path> sends one)", snapshot.untracked),
    ...list("NOT sent: changes inside these submodules", snapshot.dirtySubmodules),
  ].join("\n");
}

const howToAsk = (config: TestCiConfig) => `Leon approves every run on CI.
1. Run it with --dry-run. That sends nothing, and prints what would be sent and an approval ID.
2. Ask Leon with the AskUserQuestion tool (plain text does not alert them). Say which tests, why
   the Mac cannot run them, which code is sent where and that it is public, with the list of
   changed files, the runner type (say so if it is macOS) and the estimated minutes.
3. Only if Leon says yes, run the same command with --leon-approved <approval ID>.
One yes covers one run. A yes from another agent, from an earlier run, or from a permission prompt
that an agent answered does not count. No answer means no.
Command: ${config.command}`;

const usage = (config: TestCiConfig) => `Usage: ${config.command} [options] [tests...]

Runs tests of this checkout, uncommitted changes to tracked files included, on GitHub's runners.
Without tests or --suite, it runs all suites.

Suites:
${Object.entries(config.suites)
  .map(([name, suite]) => `  ${name.padEnd(14)} ${suite.description}, on ${runnerName(suite)}`)
  .join("\n")}

Options:
  --suite <name>         A suite to run; can be repeated
  --add <path>           Also send this untracked file or directory; can be repeated
  --dry-run              Only show what would run and be sent
  --leon-approved <id>   The approval ID that Leon said yes to
  --timeout <minutes>    When to cancel the run and fail (default ${DEFAULT_TIMEOUT_MINUTES})

${howToAsk(config)}`;

async function findRun(config: TestCiConfig, id: string): Promise<number | undefined> {
  const args = [
    "--workflow",
    config.workflow,
    "--limit",
    "200",
    "--json",
    "databaseId,displayTitle",
  ];
  const runs: { databaseId: number; displayTitle: string }[] = JSON.parse(
    await run(["gh", "run", "list", "-R", config.repository, ...args]),
  );
  return runs.find((candidate) => candidate.displayTitle.includes(id))?.databaseId;
}

async function logOf(config: TestCiConfig, runId: number): Promise<string> {
  // GitHub can take a moment to have the log of a run that just ended.
  for (let attempt = 0; attempt < 4; attempt += 1) {
    const command = ["gh", "run", "view", String(runId), "-R", config.repository, "--log-failed"];
    const log = await run(command).catch(() => "");
    if (log.trim()) return log;
    await Bun.sleep(5_000);
  }
  return "";
}

/** Whether every chosen suite ran and passed. A run whose jobs were skipped also ends in success. */
export function passed(result: Pick<Run, "conclusion" | "jobs">, suites: string[]): boolean {
  return (
    result.conclusion === "success" &&
    suites.every((suite) =>
      result.jobs.some((job) => job.name === suite && job.conclusion === "success"),
    )
  );
}

/** Pushes the snapshot, runs the workflow on it, and always removes the branch again. */
async function runOnCi(
  config: TestCiConfig,
  root: string,
  { suites, tests }: Selection,
  snapshot: Snapshot,
  id: string,
  timeoutMinutes: number,
): Promise<boolean> {
  // A URL rather than `origin`, so that no remote-tracking branch appears in the checkout.
  const url = `https://github.com/${config.repository}.git`;
  const branch = `refs/heads/${BRANCH_PREFIX}${id}`;
  const deadline = Date.now() + timeoutMinutes * 60_000;
  let stopped: string | undefined;
  const stop = (signal: string) => {
    stopped = `stopped by ${signal}`;
  };
  process.on("SIGINT", stop);
  process.on("SIGTERM", stop);
  const wait = async (ms: number) => {
    const end = Date.now() + ms;
    while (!stopped && Date.now() < end) await Bun.sleep(500);
    if (!stopped && Date.now() > deadline) stopped = `not finished after ${timeoutMinutes} minutes`;
    if (stopped) throw new Error(stopped);
  };

  let runId: number | undefined;
  let finished = false;
  let dispatched = false;
  try {
    await run(["git", "push", "--quiet", url, `${snapshot.commit}:${branch}`], { cwd: root });
    const inputs = {
      id,
      ref: snapshot.commit,
      suites: JSON.stringify(suites),
      tests: tests.join("\n"),
    };
    dispatched = true;
    await run(
      [
        "gh",
        "workflow",
        "run",
        config.workflow,
        "-R",
        config.repository,
        "--ref",
        config.defaultBranch,
        "--json",
      ],
      { input: JSON.stringify(inputs) },
    );
    const startBy = Date.now() + START_TIMEOUT_MS;
    while (runId === undefined) {
      if (Date.now() > startBy) throw new Error("GitHub did not start the run");
      await wait(3_000);
      runId = await findRun(config, id).catch(() => undefined);
    }
    console.log(`Started: https://github.com/${config.repository}/actions/runs/${runId}`);

    let result: Run | undefined;
    while (result?.status !== "completed") {
      await wait(POLL_MS);
      const fields = "status,conclusion,url,jobs";
      const view = ["gh", "run", "view", String(runId), "-R", config.repository, "--json", fields];
      // An error of the network says nothing about the run: the deadline still applies.
      result = await run(view).then(JSON.parse, () => result);
    }
    finished = true;
    const ok = passed(result, suites);
    if (!ok) console.log(`\n${extractFailures(await logOf(config, runId))}\n`);
    for (const job of result.jobs.filter((job) => job.conclusion !== "skipped")) {
      console.log(`${job.name}: ${job.conclusion}`);
    }
    console.log(`${ok ? "PASS" : `FAIL (${result.conclusion})`} ${result.url}`);
    return ok;
  } finally {
    if (dispatched && !finished) {
      runId ??= await findRun(config, id).catch(() => undefined);
      if (runId !== undefined) {
        await run(["gh", "run", "cancel", String(runId), "-R", config.repository]).then(
          () => console.error("Cancelled the run."),
          (error) => console.error(`Could not cancel run ${runId}: ${error.message}`),
        );
      }
    }
    const remains = await run(["git", "ls-remote", url, branch]).catch(() => branch);
    if (remains.trim()) {
      await run(["git", "push", "--quiet", url, `:${branch}`], { cwd: root }).catch((error) =>
        console.error(
          `Delete the temporary branch by hand, git push ${url} :${branch}\n${error.message}`,
        ),
      );
    }
    process.off("SIGINT", stop);
    process.off("SIGTERM", stop);
  }
}

async function main(config: TestCiConfig, args: string[]): Promise<number> {
  const { values, positionals } = parseArgs({
    args,
    allowPositionals: true,
    options: {
      suite: { type: "string", multiple: true, default: [] },
      add: { type: "string", multiple: true, default: [] },
      "dry-run": { type: "boolean", default: false },
      "leon-approved": { type: "string" },
      timeout: { type: "string", default: String(DEFAULT_TIMEOUT_MINUTES) },
      help: { type: "boolean", short: "h", default: false },
    },
  });
  if (values.help) {
    console.log(usage(config));
    return 0;
  }
  const timeoutMinutes = Number(values.timeout);
  if (!(timeoutMinutes > 0)) throw new UsageError("--timeout takes a number of minutes");
  const approval = values["leon-approved"];
  if (!values["dry-run"] && approval === undefined) {
    throw new UsageError(
      `nothing was sent or run: this needs Leon's approval.\n\n${howToAsk(config)}`,
    );
  }

  const root = (await run(["git", "rev-parse", "--show-toplevel"])).trim();
  const origin = (await run(["git", "remote", "get-url", "origin"], { cwd: root })).trim();
  if (!origin.replace(/\.git$/, "").endsWith(`github.com/${config.repository}`)) {
    throw new UsageError(`run this in a checkout of ${config.repository}, not of ${origin}`);
  }
  const fromRoot = (path: string) => relative(root, resolve(path));
  const snapshot = await takeSnapshot(root, config.defaultBranch, values.add.map(fromRoot));

  // Paths may be relative to the current directory; the runner starts at the root.
  const tests = await Promise.all(
    positionals.map(async (test) => {
      if (!test.includes("/")) return test;
      for (const path of [fromRoot(test), test.replace(/^\.\//, "")]) {
        const object = `${snapshot.commit}:${path}`;
        if (
          await run(["git", "cat-file", "-e", object], { cwd: root }).then(
            () => true,
            () => false,
          )
        )
          return path;
      }
      throw new UsageError(
        `${test} is not among the files that are sent; is it untracked? See --add`,
      );
    }),
  );
  const selection = selectTests(config, values.suite, tests);

  const visibility: string = JSON.parse(
    await run(["gh", "repo", "view", config.repository, "--json", "visibility"]),
  ).visibility;
  if (selection.suites.some((suite) => isMac(config.suites[suite]!)) && visibility !== "PUBLIC") {
    throw new Error(
      `${config.repository} is not public, so GitHub would bill Leon for a macOS runner`,
    );
  }

  console.log(describePlan(config, selection, snapshot, visibility));
  const diff = ["diff", "--no-renames", "--no-ext-diff", "--no-textconv", "--text", "-U0"];
  const secrets = findSecrets(
    await run(["git", "-c", "core.quotepath=off", ...diff, snapshot.base, snapshot.commit], {
      cwd: root,
    }),
  );
  if (secrets.length > 0) {
    const places = secrets.map(
      ({ file, line, kind }) => `  ${file}${line ? `:${line}` : ""}: ${kind}`,
    );
    throw new Error(
      `nothing was sent: this looks like it has secrets in it.\n${places.join("\n")}`,
    );
  }

  if (values["dry-run"]) {
    const nonce = crypto.randomUUID().slice(0, 8);
    console.log(
      `\nNothing was sent. Approval ID: ${approvalId(nonce, snapshot, selection)}\n\n${howToAsk(config)}`,
    );
    return 0;
  }
  if (approval !== approvalId(approval!.split("-")[0]!, snapshot, selection)) {
    throw new UsageError(
      "nothing was sent: the code or the tests are not the ones that this approval ID is for. " +
        "Run it with --dry-run and ask Leon again.",
    );
  }
  if ((await findRun(config, approval)) !== undefined) {
    throw new UsageError(
      "nothing was sent: this approval was used for a run already. Ask Leon again.",
    );
  }
  console.log();
  return (await runOnCi(config, root, selection, snapshot, approval, timeoutMinutes)) ? 0 : 1;
}

export async function testCi(config: TestCiConfig): Promise<never> {
  try {
    process.exit(await main(config, process.argv.slice(2)));
  } catch (error) {
    console.error(`[test-ci] ${error instanceof Error ? error.message : error}`);
    process.exit(error instanceof UsageError ? 2 : 1);
  }
}
