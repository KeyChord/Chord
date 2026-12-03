import { cn } from "@chord/com.npmjs.utils-cn";
import { desktopPlatform } from "@chord/dev.improve.chord.lib.state/desktop-platform";
import {
  activationKeyName,
  type ActivationKeys,
} from "@chord/dev.improve.chord.lib.state/activation-keys";
import { practiceKeyCodes } from "#practice";

interface MapKey {
  code: string;
  label?: string;
  width?: number;
}

const keys = (characters: string): MapKey[] =>
  practiceKeyCodes(characters).map((code, index) => ({ code, label: characters[index] }));

const modifier = (code: string, width = 1): MapKey => ({
  code,
  label: activationKeyName(code).replace(/^(Left|Right) /, ""),
  width,
});

const ROWS: MapKey[][] = [
  [...keys("1234567890-="), { code: "Backspace", width: 1.8 }],
  [{ code: "Tab", width: 1.5 }, ...keys("qwertyuiop[]\\")],
  [{ code: "CapsLock", width: 1.8 }, ...keys("asdfghjkl;'"), { code: "Enter", width: 1.8 }],
  [modifier("ShiftLeft", 2.3), ...keys("zxcvbnm,./"), modifier("ShiftRight", 2.3)],
  [
    ...(desktopPlatform === "macos"
      ? [
          { code: "Fn", label: "fn" },
          modifier("ControlLeft"),
          modifier("AltLeft"),
          modifier("MetaLeft", 1.3),
        ]
      : [modifier("ControlLeft"), modifier("MetaLeft"), modifier("AltLeft", 1.3)]),
    { code: "Space", width: 5.4 },
    ...(desktopPlatform === "macos"
      ? [modifier("MetaRight", 1.3), modifier("AltRight")]
      : [modifier("AltRight", 1.3), modifier("MetaRight")]),
    modifier("ControlRight"),
  ],
];
const mappedCodes = new Set(ROWS.flat().map((key) => key.code));

export function KeyboardMap({
  highlighted,
  pressed = [],
}: {
  /** Physical key codes to find. */
  highlighted: readonly string[];
  /** Keys that are down right now. */
  pressed?: readonly string[];
}) {
  // Extended function, navigation and keypad keys may live on a separate keyboard.
  const extraCodes = [...new Set([...highlighted, ...pressed])].filter(
    (code) => !mappedCodes.has(code),
  );
  const rows: MapKey[][] = extraCodes.length
    ? [extraCodes.map((code) => ({ code })), ...ROWS]
    : ROWS;
  return (
    <div
      role="img"
      aria-label={
        highlighted.length
          ? `Keyboard with ${highlighted.map(activationKeyName).join(", ")} highlighted`
          : "Keyboard"
      }
      className="flex w-full max-w-[560px] select-none flex-col gap-[3px] rounded-[12px] border border-black/[0.08] bg-black/[0.03] p-2 dark:border-white/10 dark:bg-white/[0.04]"
    >
      {rows.map((row, index) => (
        <div key={index} className="flex gap-[3px]">
          {row.map((key) => {
            const isPressed = pressed.includes(key.code);
            const isHighlighted = highlighted.includes(key.code);
            return (
              <div
                key={key.code}
                data-key={key.code}
                data-pressed={isPressed || undefined}
                style={{ flex: mappedCodes.has(key.code) ? (key.width ?? 1) : "0 0 auto" }}
                className={cn(
                  "flex h-[27px] min-w-0 items-center justify-center overflow-hidden whitespace-nowrap rounded-[5px] border px-1 font-mono text-[9.5px]",
                  isPressed
                    ? "border-emerald-600 bg-emerald-500 font-semibold text-white"
                    : isHighlighted
                      ? "border-primary bg-primary font-semibold text-primary-foreground"
                      : "border-black/[0.08] bg-background text-muted-foreground/70 dark:border-white/10",
                )}
              >
                {key.label ?? activationKeyName(key.code)}
              </div>
            );
          })}
        </div>
      ))}
    </div>
  );
}

/** A key named in instructions, drawn like the key it refers to. */
export function Key({ children }: { children: React.ReactNode }) {
  return (
    <kbd className="mx-[1px] inline-flex h-[20px] min-w-[20px] items-center justify-center rounded-[5px] border border-black/15 bg-background px-1.5 align-[1px] font-mono text-[11.5px] font-medium text-foreground shadow-[0_1px_0_rgba(0,0,0,0.12)] dark:border-white/20">
      {children}
    </kbd>
  );
}

/** The first Push down must happen after Leader is already held. */
export function StartChordInstruction({ keys }: { keys: ActivationKeys }) {
  return keys.leader ? (
    <>
      Hold <Key>{activationKeyName(keys.leader)}</Key>, then press and hold{" "}
      <Key>{activationKeyName(keys.push)}</Key>.
    </>
  ) : (
    <>
      Press and hold <Key>{activationKeyName(keys.push)}</Key>.
    </>
  );
}
