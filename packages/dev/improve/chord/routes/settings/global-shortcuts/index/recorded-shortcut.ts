/** Physical keys by the names Chord's shortcuts use, for keys whose name isn't their code. */
const KEY_NAMES: Record<string, string> = {
  ArrowUp: "up",
  ArrowDown: "down",
  ArrowLeft: "left",
  ArrowRight: "right",
  Backquote: "`",
  Backslash: "\\",
  BracketLeft: "[",
  BracketRight: "]",
  Comma: ",",
  Equal: "=",
  Minus: "-",
  NumpadAdd: "numadd",
  NumpadDecimal: "numdec",
  NumpadDivide: "numdiv",
  NumpadMultiply: "nummult",
  NumpadSubtract: "numsub",
  Period: ".",
  Quote: "'",
  Semicolon: ";",
  Slash: "/",
};

/** Keys whose lowercase code is already their name. */
const PLAIN_KEYS =
  /^(?:F(?:[1-9]|1\d|2[0-4])|Backspace|CapsLock|Delete|End|Enter|Home|Insert|PageDown|PageUp|Space|Tab)$/;

export interface PressedKey {
  code: string;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}

/**
 * The shortcut a key press completes, such as `cmd+shift+k`, or null while only modifiers are
 * down. It goes by physical key, because Option and Shift change the character: Option+A types
 * `å`, which names no key.
 */
export function recordedShortcut(event: PressedKey): string | null {
  const { code } = event;
  const key =
    /^Key([A-Z])$/.exec(code)?.[1]?.toLowerCase() ??
    /^Digit(\d)$/.exec(code)?.[1] ??
    /^Numpad(\d)$/.exec(code)?.[1]?.replace(/^/, "num") ??
    KEY_NAMES[code] ??
    (PLAIN_KEYS.test(code) ? code.toLowerCase() : undefined);
  if (key === undefined) return null;
  return [
    event.metaKey && "cmd",
    event.ctrlKey && "ctrl",
    event.altKey && "option",
    event.shiftKey && "shift",
    key,
  ]
    .filter(Boolean)
    .join("+");
}
