import { InstantModeModifier, type ActivationKeys } from "@chord/dev.improve.chord.lib.typeshare";
import { desktopPlatform } from "#desktop-platform";
import { instantModeModifierName } from "#instant-mode-modifier";

export type { ActivationKeys } from "@chord/dev.improve.chord.lib.typeshare";
export const DEFAULT_ACTIVATION_KEYS: ActivationKeys = { leader: "CapsLock", push: "Space" };

const digits = Array.from("0123456789");
const letters = Array.from("ABCDEFGHIJKLMNOPQRSTUVWXYZ");

const punctuation = {
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  IntlBackslash: "Intl Backslash",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
};
const numpadOperators = {
  NumpadDecimal: "Numpad .",
  NumpadMultiply: "Numpad ×",
  NumpadAdd: "Numpad +",
  NumpadDivide: "Numpad /",
  NumpadSubtract: "Numpad −",
  NumpadEqual: "Numpad =",
  NumpadEnter: "Numpad Enter",
};

export const ACTIVATION_KEY_GROUPS = [
  { label: "Common keys", codes: ["CapsLock", "Space"] },
  {
    label: "Modifiers",
    codes: [
      "ShiftLeft",
      "ShiftRight",
      "ControlLeft",
      "ControlRight",
      "AltLeft",
      "AltRight",
      "MetaLeft",
      "MetaRight",
      ...(desktopPlatform === "macos" ? ["Fn"] : []),
    ],
  },
  { label: "Letters", codes: letters.map((letter) => `Key${letter}`) },
  { label: "Digits", codes: digits.map((digit) => `Digit${digit}`) },
  {
    label: "Function keys",
    codes: Array.from({ length: desktopPlatform === "macos" ? 19 : 24 }, (_, i) => `F${i + 1}`),
  },
  { label: "Punctuation", codes: Object.keys(punctuation) },
  {
    label: "Editing and navigation",
    codes: [
      "Enter",
      "Escape",
      "Backspace",
      "Tab",
      "Insert",
      "Delete",
      "Home",
      "End",
      "PageUp",
      "PageDown",
      "ArrowLeft",
      "ArrowRight",
      "ArrowUp",
      "ArrowDown",
    ],
  },
  {
    label: "Numeric keypad",
    codes: [...digits.map((digit) => `Numpad${digit}`), ...Object.keys(numpadOperators)],
  },
];

const names: Record<string, string> = {
  Fn: "Fn / Globe",
  CapsLock: "Caps Lock",
  ...punctuation,
  ...numpadOperators,
  PageUp: "Page Up",
  PageDown: "Page Down",
  ArrowLeft: "Left Arrow",
  ArrowRight: "Right Arrow",
  ArrowUp: "Up Arrow",
  ArrowDown: "Down Arrow",
};

const modifierCodes = {
  Shift: InstantModeModifier.Shift,
  Control: InstantModeModifier.Control,
  Alt: InstantModeModifier.Alt,
  Meta: InstantModeModifier.Meta,
} as const;

/** The keycap name for a physical KeyboardEvent.code, including the side of a modifier. */
export function activationKeyName(code: string): string {
  const modifier = /^(Shift|Control|Alt|Meta)(Left|Right)$/.exec(code);
  if (modifier) {
    const kind = modifierCodes[modifier[1] as keyof typeof modifierCodes];
    return modifier[2] + " " + instantModeModifierName(kind);
  }
  return names[code] ?? code.replace(/^(Key|Digit)/, "").replace(/^Numpad(\d)$/, "Numpad $1");
}

/** A normal press of these keys can enter text into the focused app. */
export function isPrintableActivationKey(code: string): boolean {
  return (
    code === "Space" ||
    code === "IntlBackslash" ||
    activationKeyName(code).length === 1 ||
    (code.startsWith("Numpad") && code !== "NumpadEnter")
  );
}

export function activationKeysLabel({ leader, push }: ActivationKeys): string {
  return leader
    ? `${activationKeyName(leader)} + ${activationKeyName(push)}`
    : activationKeyName(push);
}

/**
 * Whether a chord can start in Instant Mode with this modifier and Push: Push has to be a
 * key of its own, not Caps Lock, whose presses are toggles, nor a side of the modifier.
 */
export function canStartInInstantMode(
  modifier: InstantModeModifier,
  keys: ActivationKeys,
): boolean {
  const code = modifier[0]!.toUpperCase() + modifier.slice(1);
  return keys.push !== "CapsLock" && !keys.push.startsWith(code);
}

/** Activation consumes the selected side, so only the other side can trigger Instant Mode. */
export function availableInstantModeKey(
  modifier: InstantModeModifier,
  keys: ActivationKeys,
): string | undefined {
  const code = modifier[0]!.toUpperCase() + modifier.slice(1);
  const available = [code + "Left", code + "Right"].filter(
    (key) => key !== keys.push && key !== keys.leader,
  );
  if (available.length === 2) return instantModeModifierName(modifier);
  return available[0] && activationKeyName(available[0]);
}
