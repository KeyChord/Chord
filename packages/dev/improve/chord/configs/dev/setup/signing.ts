/**
 * Signing for local development builds. macOS ties Chord's Accessibility grant to the app's
 * designated requirement, so every rebuild must be signed by the same certificate or the grant
 * stops applying. Ad-hoc signing changes the requirement on every build.
 *
 * Without an Apple Development (or configured) identity, setup creates a self-signed code-signing
 * certificate. Its designated requirement is `identifier … and certificate leaf = H"<hash>"`,
 * which every build signed with it shares. macOS doesn't trust the certificate, and nothing needs
 * it to: codesign signs with it, and the Accessibility grant only compares the requirement.
 *
 * The certificate lives in a keychain of its own, outside the login keychain and its search
 * list, with a generated password stored beside it (readable only by the user). That keeps
 * signing free of password prompts and keeps the identity out of other tools' way. It can only
 * sign: it vouches for nothing beyond this machine's development builds.
 */
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { capture } from "#steps";

export const LOCAL_IDENTITY_NAME = "Chord Development (Local)";

export type SigningIdentity = {
  /** A name or SHA-1 hash to pass to `codesign --sign`. */
  identity: string;
  /** The keychain holding it, when it isn't on the default search list. */
  keychain?: string;
  /** For people: where the identity came from. */
  description: string;
};

export type Identity = { hash: string; name: string };

/** Parses `security find-identity` output: `  1) <SHA-1> "<name>"` per identity. */
export function parseIdentities(listing: string): Identity[] {
  const identities: Identity[] = [];
  const seen = new Set<string>();
  for (const match of listing.matchAll(/^\s*\d+\)\s+([0-9A-F]{40})\s+"([^"]+)"/gm)) {
    const [, hash, name] = match;
    // The listing repeats each identity under "Valid identities only".
    if (seen.has(hash!)) continue;
    seen.add(hash!);
    identities.push({ hash: hash!, name: name! });
  }
  return identities;
}

/**
 * Picks an existing identity: the one tauri.conf.json names (the maintainer's), else any Apple
 * Development identity. Developer ID identities are left alone: they're for distribution.
 */
export function chooseExistingIdentity(
  valid: Identity[],
  configured: string | undefined,
): Identity | undefined {
  return (
    valid.find((identity) => identity.name === configured) ??
    valid.find((identity) => identity.name.startsWith("Apple Development:"))
  );
}

export function existingIdentity(configured: string | undefined): SigningIdentity | undefined {
  const override = process.env.CHORD_DEV_SIGNING_IDENTITY ?? process.env.APPLE_SIGNING_IDENTITY;
  if (override) {
    return { identity: override, description: `${override} (from the environment)` };
  }
  const listing = capture(["security", "find-identity", "-v", "-p", "codesigning"]) ?? "";
  const identity = chooseExistingIdentity(parseIdentities(listing), configured);
  return identity && { identity: identity.hash, description: identity.name };
}

export function localSigningDirectory(): string {
  return join(
    homedir(),
    "Library/Application Support/com.leonsilicon.chord.development/local-signing",
  );
}

function localPaths(directory: string) {
  return {
    keychain: join(directory, "signing.keychain-db"),
    password: join(directory, "keychain-password"),
  };
}

/** The self-signed identity, if setup already created it. */
export function localIdentity(directory = localSigningDirectory()): SigningIdentity | undefined {
  const paths = localPaths(directory);
  if (!existsSync(paths.keychain) || !existsSync(paths.password)) return undefined;
  // Untrusted, so not listed with -v.
  const listing = capture(["security", "find-identity", "-p", "codesigning", paths.keychain]);
  const identity = parseIdentities(listing ?? "").find(
    (candidate) => candidate.name === LOCAL_IDENTITY_NAME,
  );
  return (
    identity && {
      identity: identity.hash,
      keychain: paths.keychain,
      description: `${LOCAL_IDENTITY_NAME}, self-signed (${paths.keychain})`,
    }
  );
}

function security(args: string[], what: string): void {
  const result = Bun.spawnSync(["security", ...args], { stdin: "ignore", stderr: "pipe" });
  if (result.exitCode !== 0) {
    throw new Error(`${what} failed: ${result.stderr.toString().trim()}`);
  }
}

function openssl(args: string[], what: string): void {
  // macOS's /usr/bin/openssl (LibreSSL) writes PKCS#12 files the keychain can import; a
  // Homebrew OpenSSL 3 earlier on PATH would need -legacy.
  const result = Bun.spawnSync(["/usr/bin/openssl", ...args], { stdin: "ignore", stderr: "pipe" });
  if (result.exitCode !== 0) {
    throw new Error(`${what} failed: ${result.stderr.toString().trim()}`);
  }
}

/** Creates the self-signed identity and its keychain. Run only when `localIdentity` finds none. */
export function createLocalIdentity(directory = localSigningDirectory()): SigningIdentity {
  const paths = localPaths(directory);
  mkdirSync(directory, { recursive: true, mode: 0o700 });
  // A keychain left from an interrupted run would make create-keychain fail.
  rmSync(paths.keychain, { force: true });
  const work = mkdtempSync(join(tmpdir(), "chord-signing-"));
  try {
    const config = join(work, "certificate.cnf");
    writeFileSync(
      config,
      [
        "[req]",
        "distinguished_name=dn",
        "x509_extensions=ext",
        "prompt=no",
        "[dn]",
        `CN=${LOCAL_IDENTITY_NAME}`,
        "[ext]",
        "basicConstraints=critical,CA:false",
        "keyUsage=critical,digitalSignature",
        "extendedKeyUsage=critical,codeSigning",
        "",
      ].join("\n"),
    );
    const key = join(work, "key.pem");
    const certificate = join(work, "certificate.pem");
    const bundle = join(work, "identity.p12");
    const password = new Bun.CryptoHasher("sha256")
      .update(crypto.getRandomValues(new Uint8Array(32)))
      .digest("hex");
    openssl(
      [
        "req",
        "-x509",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-days",
        "3650",
        "-config",
        config,
        "-keyout",
        key,
        "-out",
        certificate,
      ],
      "creating the signing certificate",
    );
    openssl(
      [
        "pkcs12",
        "-export",
        "-inkey",
        key,
        "-in",
        certificate,
        "-out",
        bundle,
        "-passout",
        `pass:${password}`,
      ],
      "packaging the signing certificate",
    );
    security(["create-keychain", "-p", password, paths.keychain], "creating the signing keychain");
    // No -l and no -t: the keychain stays unlocked until logout, never on sleep or a timer.
    security(["set-keychain-settings", paths.keychain], "configuring the signing keychain");
    security(["unlock-keychain", "-p", password, paths.keychain], "unlocking the signing keychain");
    security(
      [
        "import",
        bundle,
        "-k",
        paths.keychain,
        "-P",
        password,
        "-f",
        "pkcs12",
        "-T",
        "/usr/bin/codesign",
      ],
      "importing the signing certificate",
    );
    // Lets codesign use the key without asking.
    security(
      [
        "set-key-partition-list",
        "-S",
        "apple-tool:,apple:,codesign:",
        "-s",
        "-k",
        password,
        paths.keychain,
      ],
      "allowing codesign to use the signing key",
    );
    writeFileSync(paths.password, password, { mode: 0o600 });
    chmodSync(paths.password, 0o600);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
  const identity = localIdentity(directory);
  if (!identity) throw new Error(`the new signing keychain has no ${LOCAL_IDENTITY_NAME} identity`);
  return identity;
}

/** Unlocks a keychain setup created; after a logout it is locked again. */
export function unlockLocalKeychain(identity: SigningIdentity): void {
  if (!identity.keychain) return;
  const password = readFileSync(localPaths(dirname(identity.keychain)).password, "utf8").trim();
  security(
    ["unlock-keychain", "-p", password, identity.keychain],
    "unlocking the signing keychain",
  );
}

/** `codesign` arguments that select the identity, including its keychain. */
export function signArgs(identity: SigningIdentity): string[] {
  return [
    "--sign",
    identity.identity,
    ...(identity.keychain ? ["--keychain", identity.keychain] : []),
  ];
}
