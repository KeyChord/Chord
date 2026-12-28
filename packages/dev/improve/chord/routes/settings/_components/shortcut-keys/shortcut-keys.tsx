import {
  CAPS_SPACE_LABEL,
  ActivationKeyLabel,
  hasKeySymbol,
  Kbd,
  KbdGroup,
  KeyLabel,
} from "@chord/dev.improve.chord.components.ui.kbd";
import getPrettyKey from "pretty-key";

// Key names used in shortcuts that pretty-key doesn't recognize.
const KEY_ALIASES = new Map([
  ["meta", "⌘"],
  ["ctrl", "⌃"],
  ["control", "⌃"],
  ["alt", "⌥"],
  ["caps_lock", "⇪"],
  ["globe", "🌐"],
]);

export function ActivationShortcutKeys({ label }: { label: string }) {
  return (
    <Kbd
      className="shortcut-key"
      data-symbol={label === CAPS_SPACE_LABEL ? "" : undefined}
      title={label}
    >
      <ActivationKeyLabel label={label} />
    </Kbd>
  );
}

export function ShortcutKeys({ shortcut }: { shortcut: string }) {
  const chords = shortcut.split(" ").map((chord) => chord.split("+"));

  return (
    <div className="flex flex-wrap items-center gap-1.5">
      {chords.map((chordKeys, index) => {
        const capsSpace =
          index === 0 &&
          /^(caps|caps_?lock)$/i.test(chordKeys[0] ?? "") &&
          /^space(bar)?$/i.test(chordKeys[1] ?? "");
        const keys = capsSpace ? chordKeys.slice(2) : chordKeys;
        return (
          <div key={index} className="flex items-center gap-1.5">
            <KbdGroup>
              {capsSpace && <ActivationShortcutKeys label={CAPS_SPACE_LABEL} />}
              {keys.map((key) => (
                <ShortcutKey key={key} shortcutKey={key} />
              ))}
            </KbdGroup>
            {index < chords.length - 1 ? (
              <span className="text-xs text-muted-foreground">then</span>
            ) : null}
          </div>
        );
      })}
    </div>
  );
}

function ShortcutKey({ shortcutKey }: { shortcutKey: string }) {
  const name = shortcutKey.toLowerCase();
  switch (name) {
    case "esc":
    case "escape":
      return (
        <Kbd className="shortcut-key" data-symbol="" data-compact="">
          esc
        </Kbd>
      );
    case "space":
    case "spacebar":
      return <Kbd className="shortcut-key">Space</Kbd>;
    default: {
      const key = KEY_ALIASES.get(name) ?? getPrettyKey(shortcutKey);
      return (
        <Kbd className="shortcut-key" data-symbol={hasKeySymbol(key) ? "" : undefined}>
          <KeyLabel label={key} />
        </Kbd>
      );
    }
  }
}
