import { dirname, join } from "node:path";

const git = (...args: string[]) =>
  Bun.spawnSync(["git", ...args], { cwd: import.meta.dir })
    .stdout.toString()
    .trim();

/** The checkout of Chord that this file is in, a worktree or the main one. */
export const checkout = git("rev-parse", "--show-toplevel");
/** The main checkout. The KeyChord folder around it has the sibling repositories. */
export const mainCheckout = dirname(git("rev-parse", "--path-format=absolute", "--git-common-dir"));
export const keychord = dirname(mainCheckout);

const build = join(mainCheckout, ".build");
export const TEMPLATES = join(build, "templates");
/** Short, and without the word "eval": an agent sees this path. */
export const WORLDS = join(build, "w");
export const SETUPS = join(build, "agent-evals/setups");
export const RUNS = join(build, "agent-evals/runs");
