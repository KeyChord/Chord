// Run after building Chord and the Swift fixture; every child has a hang timeout.
import { resolve } from "node:path";

const [chord, addon] = process.argv.slice(2).map((path) => resolve(path));
if (!chord || !addon) throw new Error("usage: bun check.ts <chord> <libAsyncProbe.dylib>");
const script = Bun.fileURLToPath(new URL("verify.ts", import.meta.url));

for (const [command, topLevel, succeeds] of [
  [["bun", script], "1", true],
  [["js", script], "1", true],
  [["bun", script], "fail", false],
  [["run", script, "verify"], "0", true],
  [["run", script, "fail"], "0", false],
] as const) {
  const result = Bun.spawnSync([chord, ...command], {
    env: { ...process.env, CHORD_ASYNC_ADDON: addon, CHORD_ASYNC_TOP_LEVEL: topLevel },
    timeout: 10_000,
  });
  const [stdout, stderr] = [result.stdout.toString(), result.stderr.toString()];
  const passed =
    result.exitedDueToTimeout !== true &&
    result.success === succeeds &&
    (succeeds ? stdout.includes("native-async-ok") : stderr.includes("expectedFailure"));
  if (!passed) throw new Error(`${command.join(" ")} failed\n${stdout}\n${stderr}`);
  console.log("PASS", command[0], succeeds ? "success" : "error propagation");
}
