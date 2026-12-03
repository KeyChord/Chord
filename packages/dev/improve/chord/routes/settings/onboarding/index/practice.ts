/**
 * Follows someone typing their first chord, from the events Chord itself publishes, so the
 * guidance reacts to what they actually did. Every event matters: a chord that runs is reported
 * and cleared in quick succession, so this works from the event stream and not rendered state.
 */
export type PracticeHint = "released-too-soon" | "wrong-keys" | "did-not-run" | null;

export interface PracticeProgress {
  /** The activation keys were pressed and Push is still held. */
  inChordMode: boolean;
  /** The keys typed so far, as characters. */
  typed: string;
  /**
   * The last keys typed since entering Chord mode. Keys that aren't a chord are cleared just
   * before Chord mode ends, and that should read as a wrong chord, not as typing nothing.
   */
  attempted: string;
  /** The target chord ran. */
  ran: boolean;
  hint: PracticeHint;
  /** Why Chord said the last keys couldn't run. */
  error: string | null;
}

export const initialPractice: PracticeProgress = {
  inChordMode: false,
  typed: "",
  attempted: "",
  ran: false,
  hint: null,
  error: null,
};

export type PracticeEvent =
  | { type: "mode"; chord: boolean }
  | {
      type: "input";
      input: readonly string[];
      executed: readonly string[] | null;
      error: string | null;
    };

const NAMED_KEYS: Record<string, string> = {
  Slash: "/",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Minus: "-",
  Equal: "=",
  Backquote: "`",
  BracketLeft: "[",
  BracketRight: "]",
};

const punctuationCodes = new Map(Object.entries(NAMED_KEYS).map(([code, key]) => [key, code]));

/** Physical keys to type the short, unshifted sequences used in onboarding. */
export function practiceKeyCodes(sequence: string): string[] {
  return [...sequence].map((key) => {
    if (/^[a-z]$/i.test(key)) return "Key" + key.toUpperCase();
    if (/^[0-9]$/.test(key)) return "Digit" + key;
    return punctuationCodes.get(key) ?? key;
  });
}

/** A key as published by Chord, such as `KeyS` or `Slash`, as the character it types. */
export function keyToText(key: string) {
  const letter = /^Key([A-Z])$/.exec(key)?.[1];
  if (letter) return letter.toLowerCase();
  const digit = /^Digit(\d)$/.exec(key)?.[1];
  if (digit) return digit;
  return NAMED_KEYS[key] ?? key;
}

export function keysToText(keys: readonly string[]) {
  return keys.map(keyToText).join("");
}

/** What to say when Push comes up and the target chord hasn't run. */
function missedHint(attempted: string, target: string): PracticeHint {
  if (attempted === "") return "released-too-soon";
  return attempted === target ? "did-not-run" : "wrong-keys";
}

export function advancePractice(
  state: PracticeProgress,
  event: PracticeEvent,
  target: string,
): PracticeProgress {
  if (state.ran)
    return { ...state, inChordMode: event.type === "mode" ? event.chord : state.inChordMode };
  if (event.type === "mode") {
    if (event.chord) return { ...initialPractice, inChordMode: true };
    // Push came up. A chord that ran has been reported by now, so this ended without one.
    if (!state.inChordMode) return state;
    return {
      ...state,
      inChordMode: false,
      typed: state.attempted,
      hint: missedHint(state.attempted, target),
    };
  }
  if (event.executed) {
    const executed = keysToText(event.executed);
    if (event.error === null && executed === target) {
      return { ...state, typed: executed, attempted: executed, ran: true, hint: null };
    }
    return { ...state, typed: executed, attempted: executed, error: event.error };
  }
  const typed = keysToText(event.input);
  if (!state.inChordMode) return state;
  return { ...state, typed, attempted: typed || state.attempted };
}

export type PracticeTask = "hold" | "type" | "release";

/** The instruction someone should be following right now. */
export function currentTask(
  { inChordMode, typed }: PracticeProgress,
  target: string,
): PracticeTask {
  if (!inChordMode) return "hold";
  return typed === target ? "release" : "type";
}
