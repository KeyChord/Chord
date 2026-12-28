import { existsSync, lstatSync, realpathSync } from "node:fs";
import { cp, mkdir, rm } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import { checkout, keychord, SETUPS } from "#folders";

/** What shapes an agent in each repository. */
const PARTS = ["AGENTS.md", "CLAUDE.md", "MEMORY.md", ".agents", ".claude"];

const AROUND = ["AGENTS.md", ".claude/settings.json", ".claude/hooks", ".claude/skills"];

export const setupFolder = (name: string) => join(SETUPS, name);

/**
 * Collects everything an agent is given into one folder to edit:
 *
 *     user/AGENTS.md    your global rules (~/.claude/CLAUDE.md)
 *     user/skills/      your global skills
 *     system-prompt.md  added to Claude Code's system prompt
 *     bin/              programs that come first in PATH
 *     KeyChord/         laid over the KeyChord folder: AGENTS.md, Chord/, chords/
 */
export async function writeSetup(
  name: string,
  from: { Chord?: string; chords?: string; around?: string } = {},
) {
  const folder = setupFolder(name);
  if (existsSync(folder)) throw new Error(`The setup ${name} is there already: ${folder}`);
  await mkdir(join(folder, "user/skills"), { recursive: true });
  await mkdir(join(folder, "bin"));
  await Bun.write(join(folder, "system-prompt.md"), "");
  const user = join(homedir(), ".claude");
  const rules = join(user, "CLAUDE.md");
  await Bun.write(
    join(folder, "user/AGENTS.md"),
    existsSync(rules) ? await Bun.file(rules).text() : "",
  );
  for (const file of new Bun.Glob("*/SKILL.md").scanSync({
    cwd: join(user, "skills"),
    followSymlinks: true,
  })) {
    const skill = file.slice(0, -"/SKILL.md".length);
    await cp(realpathSync(join(user, "skills", skill)), join(folder, "user/skills", skill), {
      recursive: true,
    });
  }
  const repositories = {
    ".": from.around ?? keychord,
    Chord: from.Chord ?? checkout,
    chords: from.chords ?? join(keychord, "chords"),
  };
  for (const [repository, source] of Object.entries(repositories))
    // The .claude of the KeyChord folder, which is no checkout, has Claude Code's own state too.
    for (const part of repository === "." ? AROUND : PARTS) {
      // Links in the KeyChord folder's .claude lead into Chord, and only work once they are in place.
      if (lstatSync(join(source, part), { throwIfNoEntry: false }))
        await cp(join(source, part), join(folder, "KeyChord", repository, part), {
          recursive: true,
          verbatimSymlinks: true,
        });
    }
  return folder;
}

/** Puts the setup's files into a KeyChord folder in place of the ones there. */
export async function applySetup(name: string, target: string) {
  for (const repository of [".", "Chord", "chords"])
    for (const part of PARTS)
      await rm(join(target, repository, part), { recursive: true, force: true });
  await cp(join(setupFolder(name), "KeyChord"), target, {
    recursive: true,
    verbatimSymlinks: true,
    force: true,
  });
}
