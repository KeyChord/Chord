#!/usr/bin/env bun
// Previews Chord's pages against a stand-in backend, without starting Chord.
// `_storybook` serves them; `_storybook build` writes a static copy to storybook-static/.
import { runCommand } from "./commands.ts";

const [subcommand, ...rest] = process.argv.slice(2);
const args = subcommand === "build"
  ? ["build", ...rest]
  : ["dev", "--port", "6006", ...(subcommand ? [subcommand] : []), ...rest];

await runCommand(["bun", "--bun", "storybook", ...args]);
