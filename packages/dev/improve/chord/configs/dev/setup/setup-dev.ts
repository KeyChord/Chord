/**
 * Builds a self-contained development app (the frontend built in, no Vite server), signs it so
 * its Accessibility grant survives rebuilds, installs it in ~/Applications and opens it. While
 * it runs it owns the keyboard and the installed Chord waits on standby; quitting it hands input
 * back (see "Input ownership across app instances" in development.md).
 *
 * `setup-dev.sh` at the repository root runs first on a fresh clone: it installs the toolchain
 * and dependencies this needs, then runs this.
 */
import {
  strayLoadPaths,
  describeStrayLoadPath,
} from "@chord/dev.improve.chord.configs.release.macos/load-paths";
import { existsSync, mkdirSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { basename, join, resolve } from "node:path";
import {
  cloneRbunArgv,
  downloadPrebuilt,
  hasRbunCheckout,
  localBunBuild,
  parseRbunPin,
  prebuiltDirectory,
  prebuiltRelease,
} from "#bun-runtime";
import {
  createLocalIdentity,
  existingIdentity,
  localIdentity,
  signArgs,
  unlockLocalKeychain,
  type SigningIdentity,
} from "#signing";
import { capture, createReporter, run, SetupError, type Reporter, type StepResult } from "#steps";

export type SetupDevOptions = {
  /** Report what is set up and what is missing, and change nothing. */
  check: boolean;
  /** Print one JSON `StepEvent` per line on stdout, for Chord's Settings to follow. */
  json: boolean;
  /** Open the app once it's installed. */
  launch: boolean;
  /** Build with optimizations: slower to compile, faster to use. */
  optimized: boolean;
  /** `self-signed` skips existing Apple Development identities. */
  signing: "auto" | "self-signed";
  /**
   * Installs a separate app, `Chord (Development <variant>)` with bundle ID
   * `com.leonsilicon.chord.development.<variant>`, with its own settings and Accessibility grant.
   */
  variant?: string;
};

const REPO_ROOT = resolve(import.meta.dir, "../../../../../../..");
const APP_DIR = join(REPO_ROOT, "apps/chord-tauri");
const SRC_TAURI = join(APP_DIR, "src-tauri");
/** Cargo.toml depends on `../../../../rbun` from src-tauri: a sibling of this repository. */
const RBUN_DIR = resolve(REPO_ROOT, "../rbun");
const INSTALL_DIR = join(homedir(), "Applications");

type DevApp = { identifier: string; productName: string };

export function devApp(baseIdentifier: string, variant: string | undefined): DevApp {
  if (variant === undefined)
    return { identifier: baseIdentifier, productName: "Chord (Development)" };
  if (!/^[a-z0-9][a-z0-9-]*$/.test(variant)) {
    throw new SetupError("a variant is lowercase letters, digits and hyphens, like `my-branch`");
  }
  return {
    identifier: `${baseIdentifier}.${variant}`,
    productName: `Chord (Development ${variant})`,
  };
}

type State = {
  app: DevApp;
  bunLibDir?: string;
  identity?: SigningIdentity;
  built?: string;
  installed: string;
};

type Step = { id: string; title: string; run(state: State): Promise<StepResult> };

export async function setupDev(options: SetupDevOptions): Promise<boolean> {
  const reporter = createReporter(options.json);
  const devConfig = await Bun.file(join(SRC_TAURI, "tauri.dev.conf.json")).json();
  let app: DevApp;
  try {
    app = devApp(devConfig.identifier, options.variant);
  } catch (error) {
    reporter.report({
      step: "options",
      title: "Options",
      status: "failed",
      detail: message(error),
    });
    return false;
  }
  const state: State = { app, installed: join(INSTALL_DIR, `${app.productName}.app`) };

  for (const step of steps(options, reporter)) {
    reporter.report({ step: step.id, title: step.title, status: "running" });
    let result: StepResult;
    try {
      result = await step.run(state);
    } catch (error) {
      result = { status: "failed", detail: message(error) };
    }
    reporter.report({ step: step.id, title: step.title, ...result });
    if (result.status === "failed" || result.status === "action-required") return false;
  }
  if (!options.check && !options.json) {
    reporter.note(
      [
        "",
        `${app.productName} is installed at ${state.installed}.`,
        "The first time, turn it on in System Settings → Privacy & Security → Accessibility.",
        "While it runs it owns the keyboard and the installed Chord waits; quit it to switch back.",
        "Run setup again after changing the code: it rebuilds and reopens the app.",
      ].join("\n"),
    );
  }
  return true;
}

/**
 * The macOS SDK for the build, when Cargo's own setting doesn't work: src-tauri/.cargo/config.toml
 * points SDKROOT into Xcode.app, which a Mac with only the Command Line Tools doesn't have.
 */
async function fallbackSdkRoot(): Promise<string | undefined> {
  const config = Bun.TOML.parse(await Bun.file(join(SRC_TAURI, ".cargo/config.toml")).text()) as {
    env?: { SDKROOT?: string };
  };
  const configured = config.env?.SDKROOT;
  if (!configured || existsSync(configured)) return undefined;
  return capture(["xcrun", "--sdk", "macosx", "--show-sdk-path"])?.trim();
}

function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function steps(options: SetupDevOptions, reporter: Reporter): Step[] {
  const { check } = options;
  return [
    {
      id: "rbun",
      title: "rbun source",
      async run() {
        if (hasRbunCheckout(RBUN_DIR)) return { status: "ok", detail: RBUN_DIR };
        if (check)
          return { status: "missing", detail: `would clone KeyChord/rbun into ${RBUN_DIR}` };
        const pin = parseRbunPin(
          await Bun.file(join(REPO_ROOT, ".github/workflows/release.yaml")).text(),
        );
        await run(reporter, cloneRbunArgv(RBUN_DIR), "cloning KeyChord/rbun");
        await run(
          reporter,
          ["git", "-C", RBUN_DIR, "checkout", "--detach", pin],
          "checking out rbun",
        );
        return { status: "done", detail: `${RBUN_DIR} at ${pin.slice(0, 12)}` };
      },
    },
    {
      id: "bun-runtime",
      title: "Bun runtime",
      async run(state) {
        if (!hasRbunCheckout(RBUN_DIR))
          return { status: "missing", detail: "needs the rbun source" };
        const local = localBunBuild(RBUN_DIR);
        if (local) {
          state.bunLibDir = local;
          return { status: "ok", detail: `rbun's own build (${local})` };
        }
        const release = await prebuiltRelease(RBUN_DIR);
        const dir = prebuiltDirectory(release);
        state.bunLibDir = dir;
        if (existsSync(join(dir, "libbun_embed.dylib"))) {
          return { status: "ok", detail: `prebuilt ${release} (${dir})` };
        }
        if (check)
          return {
            status: "missing",
            detail: `would download the prebuilt runtime ${release}`,
          };
        await downloadPrebuilt(release, dir);
        return { status: "done", detail: `downloaded ${release} into ${dir}` };
      },
    },
    {
      id: "signing",
      title: "Signing identity",
      async run(state) {
        const config = await Bun.file(join(SRC_TAURI, "tauri.conf.json")).json();
        const existing =
          options.signing === "auto"
            ? existingIdentity(config.bundle?.macOS?.signingIdentity)
            : undefined;
        const local = existing ? undefined : localIdentity();
        state.identity = existing ?? local;
        if (state.identity) return { status: "ok", detail: state.identity.description };
        if (check)
          return { status: "missing", detail: "would create a self-signed signing certificate" };
        state.identity = createLocalIdentity();
        return { status: "done", detail: state.identity.description };
      },
    },
    {
      id: "build",
      title: options.optimized ? "Build (optimized)" : "Build (debug)",
      async run(state) {
        if (check) {
          return existsSync(state.installed)
            ? { status: "ok", detail: `installed at ${state.installed}; setup rebuilds it` }
            : { status: "missing", detail: `would build and install ${state.installed}` };
        }
        if (!state.bunLibDir) throw new SetupError("no Bun runtime to build against");
        const overlay = join(SRC_TAURI, "target", "setup-dev.conf.json");
        mkdirSync(join(SRC_TAURI, "target"), { recursive: true });
        writeFileSync(
          overlay,
          JSON.stringify({
            identifier: state.app.identifier,
            productName: state.app.productName,
            // Signed below with the identity setup chose: tauri can't reach a keychain that
            // isn't on the search list.
            bundle: {
              // Otherwise tauri archives the app for the updater and demands the release
              // signing key, even for `--bundles app`.
              createUpdaterArtifacts: false,
              macOS: {
                frameworks: [join(state.bunLibDir, "libbun_embed.dylib")],
                signingIdentity: "-",
              },
            },
          }),
        );
        const env: Record<string, string | undefined> = {
          ...process.env,
          RBUN_BUN_LIB_DIR: state.bunLibDir,
          SDKROOT: process.env.SDKROOT ?? (await fallbackSdkRoot()),
          // Would override signingIdentity above.
          APPLE_SIGNING_IDENTITY: undefined,
          APPLE_CERTIFICATE: undefined,
          // Keeps debug assertions: they turn off the updater, which would replace this app with
          // a release, and keep the development conveniences (`chordd`, ../chords core file).
          ...(options.optimized ? { CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS: "true" } : {}),
        };
        await run(
          reporter,
          [
            process.execPath,
            join(APP_DIR, "_tauri.ts"),
            "build",
            ...(options.optimized ? [] : ["--debug"]),
            "--bundles",
            "app",
            "--config",
            join(SRC_TAURI, "tauri.dev.conf.json"),
            "--config",
            overlay,
          ],
          "building Chord",
          { cwd: APP_DIR, env },
        );
        const profile = options.optimized ? "release" : "debug";
        state.built = join(
          SRC_TAURI,
          "target",
          profile,
          "bundle/macos",
          `${state.app.productName}.app`,
        );
        if (!existsSync(state.built)) throw new SetupError(`the build made no ${state.built}`);
        return { status: "done", detail: state.built };
      },
    },
    {
      id: "sign",
      title: "Sign",
      async run(state) {
        if (check) return { status: "ok", detail: "every build is signed when it is made" };
        const { built, identity } = state;
        if (!built || !identity) throw new SetupError("nothing to sign");
        unlockLocalKeychain(identity);
        const sign = ["codesign", "--force", "--timestamp=none", ...signArgs(identity)];
        // Nested code first: signing the app seals what's inside it.
        const frameworks = join(built, "Contents/Frameworks");
        for (const entry of existsSync(frameworks) ? readdirSync(frameworks) : []) {
          await run(reporter, [...sign, join(frameworks, entry)], `signing ${entry}`);
        }
        await run(
          reporter,
          [
            ...sign,
            "--options",
            "runtime",
            "--entitlements",
            join(SRC_TAURI, "Entitlements.plist"),
            built,
          ],
          "signing the app",
        );
        await run(
          reporter,
          ["codesign", "--verify", "--deep", "--strict", built],
          "verifying the signature",
        );
        // Library validation is off (Entitlements.plist), so the app must not load code from
        // outside itself, such as the directory the Bun runtime was built or downloaded into.
        const stray = await strayLoadPaths(built);
        if (stray.length > 0) {
          throw new SetupError(
            `the app could load code from outside itself:\n${stray.map(describeStrayLoadPath).join("\n")}`,
          );
        }
        return { status: "done", detail: identity.description };
      },
    },
    {
      id: "install",
      title: "Install",
      async run(state) {
        if (check)
          return {
            status: existsSync(state.installed) ? "ok" : "missing",
            detail: state.installed,
          };
        const built = state.built!;
        mkdirSync(INSTALL_DIR, { recursive: true });
        const incoming = `${state.installed}.installing`;
        const outgoing = `${state.installed}.replaced-${process.pid}`;
        rmSync(incoming, { recursive: true, force: true });
        // ditto keeps the signature's extended attributes and symlinks intact.
        await run(reporter, ["ditto", built, incoming], `copying ${basename(built)}`);
        // A running copy keeps its files open, so moving it aside is safe; the launch below
        // replaces the process.
        if (existsSync(state.installed)) renameSync(state.installed, outgoing);
        renameSync(incoming, state.installed);
        rmSync(outgoing, { recursive: true, force: true });
        return { status: "done", detail: state.installed };
      },
    },
    {
      id: "launch",
      title: "Open",
      async run(state) {
        if (check || !options.launch) return { status: "ok", detail: "not opened" };
        // -n: a new launch of a development app replaces the running one, so the rebuilt app
        // takes over instead of `open` just bringing the old one forward.
        await run(reporter, ["open", "-n", state.installed], `opening ${state.app.productName}`);
        return { status: "done", detail: state.app.productName };
      },
    },
  ];
}
