import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

/**
 * Bun refuses `bun:ffi` exactly when JavaScriptCore has no JIT, so one native call tells whether
 * both work, without timing anything.
 */
const PROBE = `import { dlopen } from "bun:ffi";
const { symbols } = dlopen("/usr/lib/libSystem.B.dylib", { getpid: { args: [], returns: "i32" } });
if (symbols.getpid() !== process.pid) throw new Error("bun:ffi returned a wrong result");
console.log("jit ok");
`;

/**
 * Why the app's embedded Bun can't use its JIT, or undefined if it can. The hardened runtime
 * takes the JIT away from an app signed without the `allow-jit` entitlement, and nothing fails:
 * Bun interprets instead, several times slower. So this runs the signed app's own executable, as a
 * CLI that opens no window.
 */
export async function jitProblem(app: string): Promise<string | undefined> {
  const directory = await mkdtemp(join(tmpdir(), "chord-jit-"));
  try {
    const script = join(directory, "probe.ts");
    await Bun.write(script, PROBE);
    const probe = Bun.spawn([join(resolve(app), "Contents/MacOS/chord"), "bun", script], {
      stdin: "ignore",
      stdout: "pipe",
      stderr: "pipe",
      // It takes well under a second; this only keeps a hung app from holding up a release.
      timeout: 5 * 60_000,
    });
    const [stdout, stderr, exitCode] = await Promise.all([
      new Response(probe.stdout).text(),
      new Response(probe.stderr).text(),
      probe.exited,
    ]);
    if (exitCode === 0 && stdout.includes("jit ok")) return undefined;
    return stderr.trim() || stdout.trim() || `the probe exited with ${exitCode}`;
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
}
