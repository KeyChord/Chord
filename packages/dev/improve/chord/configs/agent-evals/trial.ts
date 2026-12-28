import { rm } from "node:fs/promises";
import { join } from "node:path";
import type { Check, EvalCase } from "#cases";
import { setupFolder } from "#setup";
import { readTranscript } from "#transcript";
import { COMMITS, makeWorld, sandboxProfile } from "#world";

export type TrialResult = {
  case: string;
  /** Undefined when Claude Code itself failed, such as at a usage limit. */
  passed: boolean | undefined;
  checks: Check[];
  dollars: number;
  turns: number;
  seconds: number;
  transcript: string;
  problem?: string;
};
export type TrialOptions = {
  id: string;
  prepared: string;
  setup: string;
  model: string;
  effort: string;
  /** The folder for the transcripts. */
  results: string;
  keep: boolean;
};

/** What a session must not inherit from the one that starts the evals. */
const inherited = /^(ORCA_|CLAUDE_CODE_|CLAUDECODE$|CLAUDE_EFFORT$|CLAUDE_PID$|CLAUDE_ENV_FILE$)/;
const outage = /usage limit|rate.?limit|overloaded|hit your .*limit|API Error|authenticat|OAuth/i;
const minutes = 15;

/**
 * Ends the session once its last turn is over and nothing runs in the background. Closing
 * stdin earlier would kill jobs that the agent is told about when they finish.
 */
async function readUntilIdle(stdout: ReadableStream<Uint8Array>, end: () => void) {
  const decoder = new TextDecoder();
  let all = "";
  let rest = "";
  let over = false;
  let running = 0;
  let timer: Timer | undefined;
  for await (const chunk of stdout) {
    const text = decoder.decode(chunk, { stream: true });
    all += text;
    const lines = (rest + text).split("\n");
    rest = lines.pop() ?? "";
    for (const line of lines.filter((line) => line.startsWith("{"))) {
      const event = JSON.parse(line);
      if (event.type === "result") over = true;
      else if (event.type === "assistant" || event.subtype === "init") over = false;
      else if (event.subtype === "background_tasks_changed") running = event.tasks?.length ?? 0;
    }
    clearTimeout(timer);
    if (over && running === 0) timer = setTimeout(end, 4000);
  }
  clearTimeout(timer);
  return all;
}

let removing = Promise.resolve();
/** One at a time beside the trials: on a busy Mac, deleting a world can take longer than cloning ten. */
const removeLater = (folder: string) =>
  (removing = removing.then(() => rm(folder, { recursive: true, force: true })));
export const removed = () => removing;

/** The process and all that it started, which would go on running without it. */
function killTree(root: number) {
  const parents = Bun.spawnSync(["ps", "-axo", "pid=,ppid="])
    .stdout.toString()
    .trim()
    .split("\n")
    .map((line) => line.trim().split(/\s+/).map(Number) as [number, number]);
  const tree = [root];
  for (const pid of tree) tree.push(...parents.filter(([, up]) => up === pid).map(([own]) => own));
  for (const pid of tree)
    try {
      process.kill(pid, "SIGKILL");
    } catch {
      // It has ended by itself.
    }
}

/** Runs one case with the user's own Claude Code and subscription in a world of its own. */
export async function runTrial(evalCase: EvalCase, options: TrialOptions): Promise<TrialResult> {
  const started = Date.now();
  const world = await makeWorld(options.id, options.prepared, options.setup);
  for (const repository of Object.keys(COMMITS)) world.run(repository, "git", "tag", "start");
  await evalCase.prepare?.(world);
  const systemPrompt = await Bun.file(join(setupFolder(options.setup), "system-prompt.md")).text();
  const claude = Bun.spawn(
    [
      "sandbox-exec",
      "-f",
      await sandboxProfile(world),
      "claude",
      "-p",
      "--input-format",
      "stream-json",
      "--output-format",
      "stream-json",
      "--verbose",
      "--model",
      options.model,
      "--effort",
      options.effort,
      // Without the user's settings, whose hooks would report each trial to Orca.
      "--setting-sources",
      "project",
      "--strict-mcp-config",
      "--no-session-persistence",
      "--plugin-dir",
      join(world.root, "user"),
      "--dangerously-skip-permissions",
      ...(systemPrompt.trim() ? ["--append-system-prompt", systemPrompt] : []),
    ],
    {
      cwd: join(world.keychord, evalCase.cwd),
      env: {
        ...Object.fromEntries(
          Object.entries(process.env).filter(([name]) => !inherited.test(name)),
        ),
        CLAUDE_ENV_FILE: join(world.root, "shell.sh"),
        CLAUDE_CODE_DISABLE_AUTO_MEMORY: "1",
      },
      stdin: "pipe",
      stdout: "pipe",
      stderr: "pipe",
    },
  );
  let late = false;
  const limit = setTimeout(() => {
    late = true;
    killTree(claude.pid);
  }, minutes * 60_000);
  claude.stdin.write(
    `${JSON.stringify({ type: "user", message: { role: "user", content: evalCase.prompt } })}\n`,
  );
  claude.stdin.flush();
  const [stdout, stderr] = await Promise.all([
    readUntilIdle(claude.stdout, () => claude.stdin.end()),
    new Response(claude.stderr).text(),
  ]);
  await claude.exited;
  clearTimeout(limit);
  const file = join(options.results, `${evalCase.name}-${options.id}`);
  const calls = await Bun.file(join(world.state, "calls")).text();
  await Promise.all([Bun.write(`${file}.jsonl`, stdout), Bun.write(`${file}.calls`, calls)]);
  const transcript = readTranscript(stdout, calls);
  const problem = late ? `ran for ${minutes} minutes` : transcript.problem;
  const checks = evalCase.checks(transcript, world);
  const diffs = Object.keys(COMMITS).map((name) => {
    // Without this, new files are left out. The checks come first, since it changes the index.
    world.run(name, "git", "add", "-A", "-N", ".");
    return world.run(name, "git", "diff", "start");
  });
  await Bun.write(`${file}.diff`, diffs.join("\n"));
  if (problem)
    checks.push({
      name: "ends by itself",
      passed: false,
      seen: `${problem} ${stderr.slice(0, 300)}`,
    });
  if (!options.keep) removeLater(world.root);
  return {
    case: evalCase.name,
    passed: problem && outage.test(problem) ? undefined : checks.every(({ passed }) => passed),
    checks,
    dollars: transcript.dollars,
    turns: transcript.turns,
    seconds: Math.round((Date.now() - started) / 1000),
    transcript: `${file}.jsonl`,
    ...(problem ? { problem } : {}),
  };
}
