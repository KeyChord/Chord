/**
 * Chord embeds Bun through KeyChord/rbun: Cargo needs rbun's source next to this repo, and the
 * linker needs `libbun_embed.dylib`. Building that dylib takes ~20 minutes and a dozen Homebrew
 * packages, but rbun publishes it for every Bun commit it pins, as release
 * `bun-embed-<first 12 of the commit>`. Setup downloads that one, the same way the release
 * workflow does, unless the rbun checkout has its own build.
 */
import { existsSync, mkdirSync, renameSync, rmSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { capture } from "#steps";

const RBUN_REPOSITORY = "https://github.com/KeyChord/rbun";
/** Where rbun's checkout keeps the pinned Bun source, a submodule setup never fetches. */
const BUN_SUBMODULE = "packages/com/github/oven-sh/bun/src";
/** Where `bun run _build-bun` in rbun writes the dylib. */
const LOCAL_BUILD = "packages/com/github/oven-sh/bun/dist/build/release";

/**
 * The rbun commit the release workflow builds Chord against, so a fresh checkout matches the
 * ABI of shipped builds. The workflow is the one place it is written down; every rbun checkout
 * step there must agree.
 */
export function parseRbunPin(workflow: string): string {
  const refs = new Set(
    [
      ...workflow.matchAll(
        /repository:\s*KeyChord\/rbun\s*\n(?:\s*#[^\n]*\n)*\s*ref:\s*([0-9a-f]{40})\b/g,
      ),
    ].map((match) => match[1]!),
  );
  if (refs.size !== 1) {
    throw new Error(
      refs.size === 0
        ? "the release workflow doesn't pin a KeyChord/rbun commit"
        : `the release workflow pins different rbun commits: ${[...refs].join(", ")}`,
    );
  }
  return [...refs][0]!;
}

export function hasRbunCheckout(rbunDir: string): boolean {
  return existsSync(join(rbunDir, "crates/rbun/Cargo.toml"));
}

/** Clones rbun without its Bun submodule, which only a local Bun build needs. */
export function cloneRbunArgv(rbunDir: string): string[] {
  return ["git", "clone", "--filter=blob:none", RBUN_REPOSITORY, rbunDir];
}

/** The Bun commit an rbun checkout pins, read from git without fetching the submodule. */
export function pinnedBunCommit(rbunDir: string): string {
  const listing = capture(["git", "-C", rbunDir, "ls-tree", "HEAD", BUN_SUBMODULE]);
  // `160000 commit <sha>\t<path>`
  const sha = listing?.trim().split(/\s+/)[2];
  if (!sha || !/^[0-9a-f]{40}$/.test(sha)) {
    throw new Error(`${rbunDir} doesn't pin a Bun commit at ${BUN_SUBMODULE}`);
  }
  return sha;
}

export function localBunBuild(rbunDir: string): string | undefined {
  const dir = join(rbunDir, LOCAL_BUILD);
  return existsSync(join(dir, "libbun_embed.dylib")) ? dir : undefined;
}

/** rbun's README downloads into the same place, so a dylib fetched either way is reused. */
export function prebuiltDirectory(bunCommit: string): string {
  return join(homedir(), ".cache/rbun", `bun-embed-${bunCommit.slice(0, 12)}`);
}

export function targetTriple(arch: string = process.arch): string {
  if (arch === "arm64") return "aarch64-apple-darwin";
  if (arch === "x64") return "x86_64-apple-darwin";
  throw new Error(`no prebuilt Bun runtime for ${arch}`);
}

export function prebuiltUrl(bunCommit: string, triple: string): string {
  return `${RBUN_REPOSITORY}/releases/download/bun-embed-${bunCommit.slice(0, 12)}/libbun_embed-${triple}.dylib`;
}

/** Downloads the prebuilt dylib into `dir` and checks it against the published SHA-256. */
export async function downloadPrebuilt(bunCommit: string, dir: string): Promise<void> {
  const url = prebuiltUrl(bunCommit, targetTriple());
  const [library, checksum] = await Promise.all([fetch(url), fetch(`${url}.sha256`)]);
  if (!library.ok || !checksum.ok) {
    throw new Error(
      `KeyChord/rbun has no prebuilt Bun runtime for Bun ${bunCommit.slice(0, 12)} (${url}: ${library.status}). ` +
        "Build it in the rbun checkout instead: `bun install && bun run _build-bun`.",
    );
  }
  const expected = (await checksum.text()).trim().split(/\s+/)[0]?.toLowerCase();
  const bytes = await library.arrayBuffer();
  const actual = new Bun.CryptoHasher("sha256").update(bytes).digest("hex");
  if (actual !== expected) {
    throw new Error(`the downloaded Bun runtime doesn't match its checksum (${url})`);
  }
  mkdirSync(dir, { recursive: true });
  const partial = join(dir, `libbun_embed.dylib.${process.pid}.partial`);
  try {
    await Bun.write(partial, bytes);
    renameSync(partial, join(dir, "libbun_embed.dylib"));
  } finally {
    rmSync(partial, { force: true });
  }
}
