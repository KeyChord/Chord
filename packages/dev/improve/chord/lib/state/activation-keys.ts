import type { ActivationKeys, InstantModeModifier } from "@chord/dev.improve.chord.lib.typeshare";
import { desktopPlatform } from "#desktop-platform";
import {
  instantModeModifierCodes,
  instantModeModifierName,
  modifierFamilyName,
} from "#instant-mode-modifier";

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

/** The keycap name for a physical KeyboardEvent.code, including the side of a modifier. */
export function activationKeyName(code: string): string {
  const modifier = /^(Shift|Control|Alt|Meta)(Left|Right)$/.exec(code);
  if (modifier) {
    return (
      modifier[2] + " " + modifierFamilyName(modifier[1] as "Shift" | "Control" | "Alt" | "Meta")
    );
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

/** How a chord starts: Leader then Push, or a single Chord key (stored as Push with no Leader). */
export type ActivationStyle = "leaderPush" | "chordKey";

export function activationStyle(keys: ActivationKeys): ActivationStyle {
  return keys.leader ? "leaderPush" : "chordKey";
}

/**
 * The keys to switch to when the activation style changes: Caps Lock + Space, or a right-hand
 * modifier for the thumb that the Instant Mode key leaves free.
 */
export function activationKeysForStyle(
  style: ActivationStyle,
  modifier: InstantModeModifier,
): ActivationKeys {
  if (style === "leaderPush") return DEFAULT_ACTIVATION_KEYS;
  const taken = instantModeModifierCodes(modifier);
  const push = CHORD_KEY_CHOICES.find((code) => !taken.includes(code)) ?? "F18";
  return { leader: null, push };
}

const CHORD_KEY_CHOICES = ["MetaRight", "AltRight", "ControlRight"];

/**
 * Whether a chord can start in Instant Mode with this modifier and Push: Push has to be a
 * key of its own, not Caps Lock, whose presses are toggles, nor a key of the modifier.
 */
export function canStartInInstantMode(
  modifier: InstantModeModifier,
  keys: ActivationKeys,
): boolean {
  return keys.push !== "CapsLock" && !instantModeModifierCodes(modifier).includes(keys.push);
}

/**
 * Activation consumes the keys it uses, so only the Instant Mode key's other keys can
 * trigger Instant Mode: undefined when none are left.
 */
export function availableInstantModeKey(
  modifier: InstantModeModifier,
  keys: ActivationKeys,
): string | undefined {
  const codes = instantModeModifierCodes(modifier);
  const available = codes.filter((key) => key !== keys.push && key !== keys.leader);
  if (available.length === codes.length) return instantModeModifierName(modifier);
  return available[0] && activationKeyName(available[0]);
}
