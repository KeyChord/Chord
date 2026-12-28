#!/usr/bin/env bun
import { chmod } from "node:fs/promises";
import { join } from "node:path";

const platform = process.platform;
if (platform !== "linux" && platform !== "win32") {
  console.error("The Bun sidecar is used only on Linux and Windows.");
  process.exit(1);
}
const host = (await Bun.$`rustc --print host-tuple`.text()).trim();
const target = process.argv[2] ?? host;
if (target !== host) {
  throw new Error(`The Bun sidecar must be staged on the target host (${target})`);
}
const suffix = platform === "win32" ? ".exe" : "";
const destination = join(import.meta.dir, "src-tauri", "binaries", `chord-bun-${target}${suffix}`);
await Bun.write(destination, Bun.file(process.execPath));
if (platform === "linux") await chmod(destination, 0o755);
