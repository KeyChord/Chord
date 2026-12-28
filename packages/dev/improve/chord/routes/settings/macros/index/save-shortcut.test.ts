import { expect, test } from "bun:test";
import { isSaveShortcut } from "#save-shortcut";

test("⌘Enter saves on macOS, and Ctrl+Enter saves on Linux and Windows", () => {
  const commandEnter = { key: "Enter", metaKey: true, ctrlKey: false };
  const ctrlEnter = { key: "Enter", metaKey: false, ctrlKey: true };
  expect(isSaveShortcut(commandEnter, "macos")).toBe(true);
  expect(isSaveShortcut(ctrlEnter, "macos")).toBe(false);
  for (const platform of ["linux", "windows"] as const) {
    expect(isSaveShortcut(ctrlEnter, platform)).toBe(true);
    expect(isSaveShortcut(commandEnter, platform)).toBe(false);
  }
});
