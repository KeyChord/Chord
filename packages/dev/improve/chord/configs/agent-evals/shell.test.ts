import { afterAll, beforeAll, expect, test } from "bun:test";
import { realpathSync } from "node:fs";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkout } from "#folders";

let root = "";
const sh = (cwd: string, command: string) => {
  const { exitCode, stdout, stderr } = Bun.spawnSync(
    ["zsh", "-fc", `. '${checkout}/.claude/hooks/shell.zsh'\n${command}`],
    { cwd: join(root, cwd) },
  );
  return { exitCode, out: stdout.toString().trim(), error: stderr.toString().trim() };
};

beforeAll(async () => {
  root = realpathSync(await mkdtemp(join(tmpdir(), "shell-")));
  Bun.spawnSync(
    [
      "sh",
      "-ec",
      `git init -q .; mkdir -p Chord/apps/a Chord/only-main chords/src Chord/.orca/worktrees/x/apps
git init -q chords; git init -q Chord; touch Chord/.orca/worktrees/x/.git
printf 'const tap = 1;\\nconst tape = 2;\\n' > chords/src/a.ts; git -C chords add -A`,
    ],
    { cwd: root },
  );
});
afterAll(() => rm(root, { recursive: true, force: true }));

test.each([
  ["Chord", "cd apps", "Chord/apps"],
  ["Chord/apps/a", "cd apps/a", "Chord/apps/a"],
  ["Chord/apps", "cd ../apps/a", "Chord/apps/a"],
  ["chords", "cd chords/src", "chords/src"],
  ["chords/src", "cd Chord", "Chord"],
])("in %s, %s goes to %s", (from, command, to) => {
  expect(sh(from, `${command} && pwd`).out).toBe(join(root, to));
});

test("a folder that exists nowhere is an error", () => {
  const { exitCode, error } = sh("Chord/apps", "cd nowhere");
  expect(exitCode).not.toBe(0);
  expect(error).toContain("no such file or directory: nowhere");
});

test("a worktree never leads into the main checkout", () => {
  expect(sh("Chord/.orca/worktrees/x/apps", "cd only-main").exitCode).not.toBe(0);
});

test("a pattern without a match is passed on", () => {
  expect(sh("chords", "echo --include=*.nothing").out).toBe("--include=*.nothing");
});

test("git grep -E finds whole words, and other options keep their meaning", () => {
  expect(sh("chords", String.raw`git grep -nE '\btap\b'`).out).toBe("src/a.ts:1:const tap = 1;");
  expect(sh("chords", String.raw`git grep -e '\btap\b' -E`).out).toBe("src/a.ts:const tap = 1;");
  expect(sh("chords", "git status --short").out).toBe("A  src/a.ts");
});
