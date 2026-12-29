import { afterEach, expect, test } from "bun:test";
import { chmod, mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { jitProblem } from "#jit";

const directories: string[] = [];
afterEach(async () => {
  for (const directory of directories.splice(0)) await rm(directory, { recursive: true });
});

/** An app whose `chord bun <script>` is `command <script>`. */
async function fakeApp(command: string) {
  const app = await mkdtemp(join(tmpdir(), "chord-jit-test-"));
  directories.push(app);
  const executable = join(app, "Contents/MacOS/chord");
  await mkdir(join(app, "Contents/MacOS"), { recursive: true });
  await Bun.write(executable, `#!/bin/sh\nshift\n${command} "$@"\n`);
  await chmod(executable, 0o755);
  return app;
}

test("a Bun with its JIT passes", async () => {
  expect(await jitProblem(await fakeApp(`exec "${process.execPath}"`))).toBeUndefined();
});

test("a Bun without its JIT is caught", async () => {
  const app = await fakeApp(`BUN_JSC_useJIT=0 exec "${process.execPath}"`);
  expect(await jitProblem(app)).toContain("bun:ffi requires the JIT");
});

test("an executable that doesn't run the probe is caught", async () => {
  expect(await jitProblem(await fakeApp("exit 3 #"))).toBe("the probe exited with 3");
  expect(await jitProblem(await fakeApp("exit 0 #"))).toBe("the probe exited with 0");
});
