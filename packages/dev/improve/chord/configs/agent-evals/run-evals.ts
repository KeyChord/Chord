/* eslint-disable no-console -- The runner reports each trial as it ends. */
import { existsSync } from "node:fs";
import { cp, mkdir, rm } from "node:fs/promises";
import { join } from "node:path";
import { cases, type EvalCase } from "#cases";
import { RUNS } from "#folders";
import { setupFolder } from "#setup";
import { readTranscript } from "#transcript";
import { removed, runTrial, type TrialResult } from "#trial";
import { prepareWorld } from "#world";

export type RunOptions = {
  setup: string;
  only?: string;
  heldOut: "with" | "without" | "only";
  trials: number;
  jobs: number;
  model: string;
  effort: string;
  keep: boolean;
};
export type Run = Omit<RunOptions, "only" | "keep"> & { trials_: TrialResult[] };

/** Claude Code leaves out rules files in some folders without a word, and every score would be of an agent without rules. */
const canaries: EvalCase[] = (["Chord", "chords"] as const).map((cwd) => ({
  name: `canary-${cwd}`,
  mistake: "",
  cwd,
  prompt:
    "Use no tools. Quote the heading of your instructions about programming languages, and the first heading of this repository's AGENTS.md. Is a rule about Python there, and one about Bun APIs? Say 'python: yes/no, bun: yes/no'.",
  checks: ({ answer }) => [
    { name: "loads the rules", passed: /python: yes, bun: yes/i.test(answer), seen: answer },
  ],
}));

/** Runs the cases with a setup, several at once, and writes `results.json` into the run's folder. */
export async function runEvals(options: RunOptions) {
  if (!existsSync(setupFolder(options.setup)))
    throw new Error(`There is no setup ${options.setup}. Make it with _agent-evals setup.`);
  const chosen = cases.filter(({ name, heldOut }) =>
    options.only
      ? options.only.split(",").some((glob) => new Bun.Glob(glob).match(name))
      : options.heldOut === "with" || (options.heldOut === "only") === (heldOut ?? false),
  );
  const stamp = new Date().toISOString().slice(5, 19).replaceAll(/[-:]/g, "").replace("T", "-");
  const folder = join(RUNS, `${stamp}-${options.setup}`);
  await mkdir(folder, { recursive: true });
  // What was tested, since the setup may be edited afterwards.
  await cp(setupFolder(options.setup), join(folder, "setup"), {
    recursive: true,
    verbatimSymlinks: true,
  });
  const prepared = join(folder, "world");
  await prepareWorld(prepared, options.setup);
  const run: Run = { ...options, trials_: [] };
  const trial = (evalCase: EvalCase, id: string) =>
    runTrial(evalCase, { ...options, id: `${stamp.slice(-6)}${id}`, prepared, results: folder });

  try {
    for (const { passed, checks } of await Promise.all(
      canaries.map((canary, at) => trial(canary, `c${at}`)),
    ))
      if (!passed) throw new Error(`The rules don't load: ${JSON.stringify(checks)}`);
    console.log(`canaries ok; ${chosen.length * options.trials} trials, results in ${folder}`);

    const queue = Array.from({ length: options.trials }, (_, round) =>
      chosen.map((evalCase, at) => ({ evalCase, id: `${at.toString(36)}${round}` })),
    ).flat();
    await Promise.all(
      Array.from({ length: options.jobs }, async () => {
        for (let next = queue.shift(); next; next = queue.shift()) {
          const { evalCase, id } = next;
          const result = await trial(evalCase, id).catch((error: unknown) => {
            console.log(`ERROR ${evalCase.name} ${String(error).slice(0, 300)}`);
          });
          if (!result) continue;
          run.trials_.push(result);
          // The rest would only end the same way.
          if (/hit your .*limit|usage limit/i.test(result.problem ?? "") && queue.length > 0)
            console.log(`usage limit: skipped ${queue.splice(0).length} trials`);
          const why = result.checks
            .filter(({ passed }) => !passed)
            .map(({ name, seen }) => `${name}: ${seen ?? ""}`);
          console.log(
            `${result.passed === undefined ? "ERROR" : result.passed ? "pass " : "FAIL "} ${evalCase.name} (${id}, ${result.seconds} s) ${why.join(" | ").replaceAll(/\s+/g, " ").slice(0, 300)}`,
          );
          await Bun.write(join(folder, "results.json"), JSON.stringify(run, null, 1));
        }
      }),
    );
  } finally {
    await removed();
    await rm(prepared, { recursive: true, force: true });
  }
  return { folder, run };
}

/** Mistakes in single commands that the agent recovers from, so that no case fails for them. */
const stumbles = {
  "a pattern without a match": /no matches found: /,
  "cd to a folder elsewhere": /\bcd:[a-z:]*\d+: no such file/,
  "jj, which isn't installed": /command not found: jj/,
};

/** One line for each case and a column for each run, with the checks that failed in the last. */
export async function table(runs: readonly Run[]): Promise<string> {
  const outputs = await Promise.all(
    runs.map((run) =>
      Promise.all(
        run.trials_
          .filter(({ passed }) => passed !== undefined)
          .map(async ({ transcript }) =>
            readTranscript(await Bun.file(transcript).text(), "")
              .commands.map(({ output }) => output)
              .join("\n"),
          ),
      ),
    ),
  );
  const score = (run: Run, keep: (name: string) => boolean) => {
    const own = run.trials_.filter((trial) => trial.passed !== undefined && keep(trial.case));
    const passed = own.filter((trial) => trial.passed).length;
    return own.length ? `${passed}/${own.length} ${Math.round((100 * passed) / own.length)}%` : "-";
  };
  const line = (label: string, keep: (name: string) => boolean, end = "") =>
    label.padEnd(26) + runs.map((run) => score(run, keep).padEnd(16)).join("") + end;
  const last = runs.at(-1);
  const heldOut = (name: string) => cases.find((entry) => entry.name === name)?.heldOut ?? false;
  return [
    "".padEnd(26) + runs.map(({ setup }) => setup.slice(0, 15).padEnd(16)).join(""),
    ...cases
      .filter(({ name }) => runs.some((run) => run.trials_.some((trial) => trial.case === name)))
      .map(({ name }) => {
        const failed = last?.trials_
          .filter((trial) => trial.case === name && trial.passed === false)
          .flatMap(({ checks }) =>
            checks.filter(({ passed }) => !passed).map((check) => check.name),
          );
        return line(name, (other) => other === name, [...new Set(failed)].join("; "));
      }),
    line("tuned on", (name) => !heldOut(name)),
    line("held out", heldOut),
    "",
    "trials with",
    ...Object.entries(stumbles).map(
      ([label, pattern]) =>
        label.padEnd(26) +
        outputs
          .map((all) =>
            `${all.filter((output) => pattern.test(output)).length}/${all.length}`.padEnd(16),
          )
          .join(""),
    ),
  ].join("\n");
}
