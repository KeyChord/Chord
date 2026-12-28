import { afterEach, beforeEach, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  approvalId,
  extractFailures,
  findSecrets,
  isMac,
  passed,
  selectTests,
  takeSnapshot,
  type TestCiConfig,
} from "#test-ci";

const config: TestCiConfig = {
  repository: "KeyChord/Chord",
  workflow: "test-ci.yaml",
  defaultBranch: "trunk",
  command: "_test-ci",
  suites: {
    bun: { runner: "ubuntu-latest", minutes: 1, description: "TypeScript" },
    rust: { runner: "macos-15", minutes: 1, description: "Rust" },
    patches: { runner: "ubuntu-latest", minutes: 1, description: "Patches", whole: true },
  },
  suiteOf: (name) => (name.endsWith(".test.ts") ? "bun" : undefined),
};

let directory: string;
beforeEach(() => {
  directory = mkdtempSync(join(tmpdir(), "test-ci-test-"));
});
afterEach(() => rmSync(directory, { recursive: true, force: true }));

function git(...args: string[]): string {
  const identity = ["-c", "user.name=Test", "-c", "user.email=test@example.com"];
  const result = Bun.spawnSync(["git", ...identity, ...args], { cwd: directory });
  if (result.exitCode !== 0) throw new Error(result.stderr.toString());
  return result.stdout.toString().trim();
}

test("a snapshot has the code as it is on disk, and leaves the checkout alone", async () => {
  // takeSnapshot makes a commit as well, so the repository itself needs an identity.
  git("init", "--quiet", "-b", "work");
  git("config", "user.name", "Test");
  git("config", "user.email", "test@example.com");
  const write = (path: string, text: string) => Bun.write(join(directory, path), text);
  await write(".gitignore", "ignored\n");
  await write("a.txt", "one\n");
  await write("deleted.txt", "one\n");
  git("add", ".");
  git("commit", "--quiet", "-m", "on GitHub");
  git("update-ref", "refs/remotes/origin/trunk", "HEAD");
  const base = git("rev-parse", "HEAD");
  await write("unpushed.txt", "two\n");
  git("add", ".");
  git("commit", "--quiet", "-m", "not pushed");
  await write("a.txt", "staged\n");
  git("add", "a.txt");
  await write("a.txt", "on disk\n");
  rmSync(join(directory, "deleted.txt"));
  await write("new.txt", "new\n");
  await write("ignored", "ignored\n");

  const state = () => [
    git("status", "--porcelain"),
    git("rev-parse", "HEAD"),
    git("for-each-ref"),
    git("diff", "--cached"),
  ];
  const before = state();
  const snapshot = await takeSnapshot(directory, "trunk");
  expect(state()).toEqual(before);

  expect(git("rev-parse", `${snapshot.commit}^`)).toBe(base);
  expect(git("show", `${snapshot.commit}:a.txt`)).toBe("on disk");
  expect(snapshot.changes).toEqual(["M\ta.txt", "D\tdeleted.txt", "A\tunpushed.txt"]);
  expect(snapshot.untracked).toEqual(["new.txt"]);

  const withNew = await takeSnapshot(directory, "trunk", ["new.txt"]);
  expect(withNew.changes).toContain("A\tnew.txt");
  expect(withNew.untracked).toEqual([]);
  expect(state()).toEqual(before);
  await expect(takeSnapshot(directory, "trunk", ["ignored"])).rejects.toThrow(/ignored/);

  const selection = { suites: ["bun"], tests: [] };
  const id = approvalId("abc", snapshot, selection);
  expect(approvalId("abc", await takeSnapshot(directory, "trunk"), selection)).toBe(id);
  expect(approvalId("abc", withNew, selection)).not.toBe(id);
  expect(approvalId("abc", snapshot, { suites: ["bun"], tests: ["a"] })).not.toBe(id);
});

test("finds what looks like a secret in added lines, with its place", () => {
  const diff = (file: string, ...added: string[]) =>
    [
      `diff --git a/${file} b/${file}`,
      `--- a/${file}`,
      `+++ b/${file}`,
      `@@ -1 +7,${added.length} @@`,
      "-old",
      ...added.map((line) => `+${line}`),
    ].join("\n");
  // Put together here, so that this file does not look like it has secrets.
  const token = `ghp_${"a1".repeat(18)}`;
  expect(findSecrets(diff("a.ts", "fine", `const x = "${token}";`))).toEqual([
    { file: "a.ts", line: 8, kind: "GitHub token" },
  ]);
  for (const secret of [
    `-----BEGIN ${"PRIVATE"} KEY-----`,
    `sk-ant-${"a1b2".repeat(8)}`,
    `API_KEY=${"a1b2".repeat(6)}`,
    `"password": "${"a1b2".repeat(6)}"`,
    `https://user:${"hunter2"}@example.com`,
  ]) {
    expect(findSecrets(diff("a.ts", secret))).toHaveLength(1);
  }
  expect(findSecrets(diff("app/.env.local", "A=1"))).toHaveLength(1);
  expect(findSecrets(diff("AuthKey.p8", "x"))).toHaveLength(1);
  for (const harmless of [
    "GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}",
    "const token = await readToken();",
    "ref: 0099419d741ae52e833598157a592e485e550a67",
    "http://localhost:1420/@vite/client",
    "++ b/.env",
  ]) {
    expect(findSecrets(diff("a.ts", harmless))).toEqual([]);
  }
});

test("runs all suites, named ones, or the one that the tests belong to", () => {
  expect(selectTests(config, [], [])).toEqual({
    suites: ["bun", "rust", "patches"],
    tests: [],
  });
  expect(selectTests(config, ["rust"], [])).toEqual({ suites: ["rust"], tests: [] });
  expect(selectTests(config, [], ["a.test.ts"])).toEqual({ suites: ["bun"], tests: ["a.test.ts"] });
  expect(selectTests(config, ["rust"], ["a"])).toEqual({ suites: ["rust"], tests: ["a"] });
  expect(() => selectTests(config, [], ["a"])).toThrow(/--suite/);
  expect(() => selectTests(config, ["patches"], ["a"])).toThrow(/as a whole/);
  expect(() => selectTests(config, ["nope"], [])).toThrow(/no suite/);
  expect(() => selectTests(config, ["rust"], ["--ignored"])).toThrow(/cannot be/);
});

test("knows every macOS runner, also one whose label does not say so", () => {
  const on = (runner: "ubuntu-latest" | "macos-15" | "xcode-27") =>
    isMac({ runner, minutes: 1, description: "" });
  expect([on("ubuntu-latest"), on("macos-15"), on("xcode-27")]).toEqual([false, true, true]);
});

test("a run passes only if every chosen suite ran", () => {
  const job = (name: string, conclusion: string) => ({ name, conclusion, status: "completed" });
  const jobs = [job("bun", "success"), job("rust", "skipped")];
  expect(passed({ conclusion: "success", jobs }, ["bun"])).toBe(true);
  expect(passed({ conclusion: "success", jobs }, ["bun", "rust"])).toBe(false);
  expect(passed({ conclusion: "cancelled", jobs }, ["bun"])).toBe(false);
});

test("cuts the failed tests out of the log", () => {
  const log = (job: string, ...text: string[]) =>
    text.map((line) => `${job}\tTest\t2026-12-28T10:00:00.0000000Z ${line}`).join("\n");
  const bun = extractFailures(
    log(
      "bun",
      "##[group]a.test.ts:",
      "(pass) first",
      "error: expected 1",
      "(fail) second",
      "(pass) third",
    ),
  );
  expect(bun).toContain("a.test.ts: (fail) second\nerror: expected 1");
  expect(bun).not.toContain("first");
  const cargo = extractFailures(
    log("rust", "test a ... FAILED", "---- a stdout ----", "panicked at x", "failures:", "    a"),
  );
  expect(cargo).toBe("== rust\n---- a stdout ----\npanicked at x");
  expect(extractFailures(log("rust", "error[E0308]: mismatched types"))).toContain("E0308");
});
