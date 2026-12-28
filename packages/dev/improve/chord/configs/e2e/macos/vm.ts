import { mkdirSync, readdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import type { ChordApp } from "#chord-app";
import { Guest } from "#guest";
import { deleteVm, findVm, listVms, runVm, tart, vmIp, type VmInfo } from "#tart";

/** Everything a test process needs to reach the VM; written by the CLI as JSON. */
export interface SessionState {
  vm: string;
  host: string;
  vncUrl: string;
  /** Absent on a `fresh` VM until someone installs Chord in it. */
  app?: ChordApp;
  /** Screenshots and logs of failed tests go here. */
  artifacts: string;
}

/** Names the JSON file with the `SessionState` of the VM under test. */
export const SESSION_ENV = "CHORD_E2E_SESSION";

export const REPO_ROOT = join(import.meta.dir, "../../../../../../..");
export const E2E_DIR = join(REPO_ROOT, "target/e2e");
/** `SessionState`s of VMs left running by `_e2e-macos up`, by VM name. */
const RUNNING_DIR = join(E2E_DIR, "running");

export interface BootedVm {
  name: string;
  host: string;
  vncUrl: string;
  guest: Guest;
  /** Resolves when tart exits; never resolves for a detached VM. */
  exited: Promise<number>;
}

/** Clones `base`, a local VM or an image, boots it headless, and waits for the desktop session. */
export async function bootClone(
  base: string,
  name: string,
  {
    logFile,
    detached = false,
    display,
  }: { logFile: string; detached?: boolean; display?: string },
): Promise<BootedVm> {
  if (!base.includes("/") && !(await findVm(base))) {
    throw new Error(`no golden VM ${base}; create it with \`vpx _e2e-macos setup\``);
  }
  await tart(["clone", base, name]);
  let guest: Guest | undefined;
  try {
    if (display) await tart(["set", name, "--display", display]);
    const { vncUrl, exited } = await runVm(name, { logFile, detached });
    guest = await Guest.connect(await vmIp(name));
    await guest.waitUntilReady();
    return { name, host: guest.host, vncUrl, guest, exited };
  } catch (error) {
    await guest?.close();
    await deleteVm(name);
    throw error;
  }
}

export async function saveRunning(state: SessionState) {
  mkdirSync(RUNNING_DIR, { recursive: true });
  await Bun.write(join(RUNNING_DIR, `${state.vm}.json`), JSON.stringify(state, null, 2));
}

export function forgetRunning(name: string) {
  rmSync(join(RUNNING_DIR, `${name}.json`), { force: true });
}

/** The VMs with a saved state, stopped ones too. Forgets those that no longer exist. */
export async function recordedVms(): Promise<VmInfo[]> {
  let names: string[] = [];
  try {
    names = readdirSync(RUNNING_DIR).map((file) => file.replace(/\.json$/, ""));
  } catch {}
  const vms = await listVms();
  return names.flatMap((name) => {
    const found = vms.find((vm) => vm.name === name);
    if (!found) forgetRunning(name);
    return found ? [found] : [];
  });
}

/** The state of a VM started with `up`: `name`, or the only one running. */
export async function loadRunning(name?: string): Promise<SessionState & { file: string }> {
  const recorded = await recordedVms();
  const names = recorded.filter((vm) => vm.running).map((vm) => vm.name);
  const chosen = name ?? (names.length === 1 ? names[0] : undefined);
  if (!chosen) {
    throw new Error(
      names.length === 0
        ? "no VM is running; start one with `vpx _e2e-macos up`"
        : `several VMs are running (${names.join(", ")}); pass one with --vm`,
    );
  }
  if (!names.includes(chosen)) {
    throw new Error(
      recorded.some((vm) => vm.name === chosen)
        ? `${chosen} is no longer running; delete it with \`vpx _e2e-macos down --vm ${chosen}\``
        : `no running VM named ${chosen}`,
    );
  }
  const file = join(RUNNING_DIR, `${chosen}.json`);
  return { ...(await Bun.file(file).json()), file };
}
