/* eslint-disable no-console -- The setup CLI writes its progress to stdout. */
/**
 * The step model `_setup-dev` reports through. Each step inspects the machine first and only acts
 * when something is missing, so running the whole setup again is always safe, and a check run
 * (`--check`) can report every step without changing anything.
 */

/**
 * - `ok`: already set up; nothing was changed.
 * - `done`: set up by this run.
 * - `missing`: a check run found it missing; a normal run would set it up.
 * - `action-required`: the person has to do something (`detail` says what), then run setup again.
 * - `failed`: setup stopped here.
 */
export type StepStatus = "running" | "ok" | "done" | "missing" | "action-required" | "failed";

/** One line of `--json` output. A step reports `running` first, then exactly one final status. */
export type StepEvent = { step: string; title: string; status: StepStatus; detail?: string };

export type StepResult = { status: Exclude<StepStatus, "running">; detail?: string };

export type Reporter = {
  /** Where subprocesses write their output: stderr in JSON mode, so stdout stays parseable. */
  childOutput: "inherit" | number;
  report(event: StepEvent): void;
  note(message: string): void;
};

const SYMBOLS: Record<Exclude<StepStatus, "running">, string> = {
  ok: "✓",
  done: "✓",
  missing: "·",
  "action-required": "!",
  failed: "✗",
};

export function createReporter(json: boolean): Reporter {
  if (json) {
    return {
      childOutput: 2,
      report: (event) => process.stdout.write(`${JSON.stringify(event)}\n`),
      note: (message) => process.stderr.write(`${message}\n`),
    };
  }
  return {
    childOutput: "inherit",
    report({ title, status, detail }) {
      if (status === "running") {
        console.log(`\n→ ${title}`);
        return;
      }
      console.log(`${SYMBOLS[status]} ${title}${detail ? `: ${detail}` : ""}`);
    },
    note: (message) => console.log(message),
  };
}

/** Thrown inside a step to stop setup with a message meant for the person, not a stack trace. */
export class SetupError extends Error {}

/** Runs a command, streaming its output; fails the step with `what` when it exits non-zero. */
export async function run(
  reporter: Reporter,
  argv: string[],
  what: string,
  options: { cwd?: string; env?: Record<string, string | undefined> } = {},
): Promise<void> {
  const child = Bun.spawn(argv, {
    cwd: options.cwd,
    // Unset variables are dropped rather than passed as "undefined".
    env: Object.fromEntries(
      Object.entries(options.env ?? process.env).filter(
        (entry): entry is [string, string] => entry[1] !== undefined,
      ),
    ),
    stdin: "ignore",
    stdout: reporter.childOutput,
    stderr: "inherit",
  });
  const forward = () => child.kill("SIGTERM");
  process.on("SIGINT", forward);
  process.on("SIGTERM", forward);
  const status = await child.exited;
  process.off("SIGINT", forward);
  process.off("SIGTERM", forward);
  if (status !== 0) throw new SetupError(`${what} failed (exit status ${status})`);
}

/** Runs a short command and returns its stdout, or `undefined` when it fails or isn't installed. */
export function capture(argv: string[], options: { cwd?: string } = {}): string | undefined {
  try {
    const result = Bun.spawnSync(argv, { cwd: options.cwd, stdin: "ignore", stderr: "pipe" });
    return result.exitCode === 0 ? result.stdout.toString() : undefined;
  } catch {
    return undefined;
  }
}
