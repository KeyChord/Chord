#!/usr/bin/env bun
/* eslint-disable no-console -- This CLI reports each app's result. */
import { jitProblem } from "#jit";

const apps = process.argv.slice(2);
if (apps.length === 0) {
  console.error("Usage: vpx _check-jit <app>...");
  console.error("  fails if a signed app's embedded Bun can't use its JIT and bun:ffi");
  process.exit(1);
}

let working = true;
for (const app of apps) {
  const problem = await jitProblem(app);
  if (!problem) {
    console.log(`${app}: its Bun has the JIT and bun:ffi`);
    continue;
  }
  working = false;
  console.error(`${app}: its Bun can't use the JIT; is it signed with allow-jit?\n${problem}`);
}
process.exit(working ? 0 : 1);
