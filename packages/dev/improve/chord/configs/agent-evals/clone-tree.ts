import { dlopen, FFIType, ptr } from "bun:ffi";

const system = dlopen("libSystem.B.dylib", {
  clonefile: { args: [FFIType.ptr, FFIType.ptr, FFIType.u32], returns: FFIType.i32 },
});
const text = (value: string) => ptr(Buffer.from(`${value}\0`));
/** `CLONE_NOFOLLOW`: a link is copied as a link. */
const keepLinks = 1;

/**
 * Copies a folder in one APFS call, which takes no space and a fraction of a second, where
 * `cp -c` clones file by file. `to` must not exist yet.
 */
export function cloneTree(from: string, to: string) {
  if (system.symbols.clonefile(text(from), text(to), keepLinks) !== 0)
    throw new Error(`Couldn't clone ${from} to ${to}`);
}
