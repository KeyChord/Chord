import { expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseRbunPin, prebuiltRelease, prebuiltUrl, targetTriple } from "#bun-runtime";
import { devApp } from "#setup-dev";
import { chooseExistingIdentity, parseIdentities } from "#signing";

const REPO_ROOT = join(import.meta.dir, "../../../../../../..");

test("reads the rbun commit the release workflow builds against", async () => {
  const workflow = await Bun.file(join(REPO_ROOT, ".github/workflows/release.yaml")).text();
  expect(parseRbunPin(workflow)).toMatch(/^[0-9a-f]{40}$/);
});

test("refuses a workflow whose rbun checkouts disagree", () => {
  const step = (ref: string) =>
    `      - uses: actions/checkout@v6\n        with:\n          repository: KeyChord/rbun\n          # a comment\n          ref: ${ref}\n`;
  expect(parseRbunPin(step("a".repeat(40)) + step("a".repeat(40)))).toBe("a".repeat(40));
  expect(() => parseRbunPin(step("a".repeat(40)) + step("b".repeat(40)))).toThrow(/different/);
  expect(() => parseRbunPin("jobs: {}")).toThrow(/doesn't pin/);
});

test("names the prebuilt Bun runtime the way rbun publishes it", () => {
  expect(targetTriple("arm64")).toBe("aarch64-apple-darwin");
  expect(targetTriple("x64")).toBe("x86_64-apple-darwin");
  expect(prebuiltUrl("bun-embed-9749a871ac9f-abi3", "aarch64-apple-darwin")).toBe(
    "https://github.com/KeyChord/rbun/releases/download/bun-embed-9749a871ac9f-abi3/libbun_embed-aarch64-apple-darwin.dylib",
  );
});

test("takes the release from the rbun checkout's manifest, and refuses one that names none", async () => {
  const rbun = mkdtempSync(join(tmpdir(), "chord-setup-rbun-"));
  const manifest = join(rbun, "npm/rbun/package.json");
  try {
    await expect(prebuiltRelease(rbun)).rejects.toThrow(/doesn't name the release/);
    await Bun.write(manifest, JSON.stringify({ rbun: { bunRevision: "9749a871ac9f" } }));
    await expect(prebuiltRelease(rbun)).rejects.toThrow(/doesn't name the release/);
    const releaseTag = "bun-embed-9749a871ac9f-abi3";
    await Bun.write(manifest, JSON.stringify({ rbun: { releaseTag } }));
    expect(await prebuiltRelease(rbun)).toBe(releaseTag);
  } finally {
    rmSync(rbun, { recursive: true, force: true });
  }
});

const LISTING = `
Policy: Code Signing
  Matching identities
  1) 1111111111111111111111111111111111111111 "Developer ID Application: Someone (TEAM)"
  2) 2222222222222222222222222222222222222222 "Apple Development: Someone (ABC)"
  3) 3333333333333333333333333333333333333333 "Chord Development (Local)" (CSSMERR_TP_NOT_TRUSTED)
     3 identities found

  Valid identities only
  1) 1111111111111111111111111111111111111111 "Developer ID Application: Someone (TEAM)"
  2) 2222222222222222222222222222222222222222 "Apple Development: Someone (ABC)"
     2 valid identities found
`;

test("parses each identity once, untrusted ones included", () => {
  expect(parseIdentities(LISTING).map((identity) => identity.name)).toEqual([
    "Developer ID Application: Someone (TEAM)",
    "Apple Development: Someone (ABC)",
    "Chord Development (Local)",
  ]);
});

test("prefers the configured identity, then Apple Development, never Developer ID", () => {
  const identities = parseIdentities(LISTING);
  expect(chooseExistingIdentity(identities, "Developer ID Application: Someone (TEAM)")?.hash).toBe(
    "1".repeat(40),
  );
  expect(chooseExistingIdentity(identities, "Apple Development: Someone Else")?.hash).toBe(
    "2".repeat(40),
  );
  expect(chooseExistingIdentity(identities.slice(0, 1), undefined)).toBeUndefined();
});

test("a variant gets its own bundle ID and app name", () => {
  const base = "com.leonsilicon.chord.development";
  expect(devApp(base, undefined)).toEqual({ identifier: base, productName: "Chord (Development)" });
  expect(devApp(base, "my-branch")).toEqual({
    identifier: `${base}.my-branch`,
    productName: "Chord (Development my-branch)",
  });
  expect(() => devApp(base, "My Branch")).toThrow();
});
