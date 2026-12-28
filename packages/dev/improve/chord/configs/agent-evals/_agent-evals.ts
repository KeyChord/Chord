#!/usr/bin/env bun
/* eslint-disable no-console -- This CLI writes its results to stdout. */
import { join } from "node:path";
import { parseArgs } from "node:util";
import { cases } from "#cases";
import { RUNS } from "#folders";
import { runEvals, table, type Run } from "#run-evals";
import { writeSetup } from "#setup";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: {
    setup: { type: "string", default: "live" },
    only: { type: "string" },
    "held-out": { type: "string", default: "with" },
    trials: { type: "string", default: "3" },
    jobs: { type: "string", default: "8" },
    model: { type: "string", default: "claude-opus-5-6" },
    effort: { type: "string", default: "medium" },
    keep: { type: "boolean", default: false },
    Chord: { type: "string" },
    chords: { type: "string" },
    around: { type: "string" },
  },
});
const [command, ...names] = positionals;

if (command === "list")
  for (const { name, mistake } of cases) console.log(`${name}\n    ${mistake}`);
else if (command === "setup" && names[0]) console.log(await writeSetup(names[0], values));
else if (command === "run") {
  const heldOut = values["held-out"];
  if (heldOut !== "with" && heldOut !== "without" && heldOut !== "only")
    throw new Error("--held-out is with, without or only");
  const { folder, run } = await runEvals({
    ...values,
    heldOut,
    trials: Number(values.trials),
    jobs: Number(values.jobs),
  });
  console.log(`\n${await table([run])}\n\n${folder}`);
} else if (command === "compare" && names.length > 0) {
  const runs = await Promise.all(
    names.map((name) => Bun.file(join(RUNS, name, "results.json")).json() as Promise<Run>),
  );
  console.log(await table(runs));
} else {
  console.log(`_agent-evals list
_agent-evals setup <name> [--Chord <checkout>] [--chords <checkout>] [--around <folder>]
_agent-evals run [--setup live] [--only <glob,…>] [--held-out with|without|only] [--trials 3] [--jobs 8]
_agent-evals compare <run> <run>…`);
  process.exitCode = command ? 1 : 0;
}
