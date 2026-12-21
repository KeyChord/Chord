import { expect, test } from "bun:test";
import { recordedShortcut } from "#recorded-shortcut";

const none = { metaKey: false, ctrlKey: false, altKey: false, shiftKey: false };

test("waits for a key while only modifiers are down", () => {
  for (const code of ["MetaLeft", "ShiftRight", "ControlLeft", "AltLeft", "Fn"]) {
    expect(recordedShortcut({ ...none, metaKey: true, code })).toBeNull();
  }
});

test("records the whole combination by physical key", () => {
  expect(recordedShortcut({ ...none, metaKey: true, shiftKey: true, code: "KeyK" })).toBe(
    "cmd+shift+k",
  );
  // Option+A types å, which is no key's name.
  expect(recordedShortcut({ ...none, altKey: true, code: "KeyA" })).toBe("option+a");
  expect(recordedShortcut({ ...none, ctrlKey: true, code: "ArrowLeft" })).toBe("ctrl+left");
  expect(recordedShortcut({ ...none, shiftKey: true, code: "Digit1" })).toBe("shift+1");
  expect(recordedShortcut({ ...none, code: "Numpad4" })).toBe("num4");
  expect(recordedShortcut({ ...none, code: "F13" })).toBe("f13");
  expect(recordedShortcut({ ...none, metaKey: true, code: "Slash" })).toBe("cmd+/");
});
