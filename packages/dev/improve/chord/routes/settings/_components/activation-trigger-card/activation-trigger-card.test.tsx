import { afterAll, expect, test } from "bun:test";
import { renderToString } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@chord/com.npmjs.tanstack__react-query";
import { InstantModeModifier } from "@chord/dev.improve.chord.lib.typeshare";
import { ShortcutKeys } from "@chord/dev.improve.chord.routes.settings._components.shortcut-keys";

const previousWindow = globalThis.window;
globalThis.window = {
  Proxy,
  navigator: { userAgent: "Macintosh" },
  screen: {},
} as unknown as Window & typeof globalThis;
const { ActivationTriggerCard } = await import("#activation-trigger-card");
afterAll(() => {
  globalThis.window = previousWindow;
});

function render(
  instantModeModifier: InstantModeModifier,
  typingSoundsEnabled = false,
  controlSpaceEnabled = false,
) {
  const client = new QueryClient();
  client.setQueryData(["tauri-observable-states"], {
    settings: { instantModeModifier, typingSoundsEnabled, controlSpaceEnabled },
  });
  return renderToString(
    <QueryClientProvider client={client}>
      <ActivationTriggerCard />
    </QueryClientProvider>,
  );
}

test("the Instant Mode key can be any modifier and shows the saved one", () => {
  const html = render(InstantModeModifier.Shift);
  expect(html).toContain("Instant Mode key");
  for (const label of ["⌘ Command", "⇧ Shift", "⌥ Option", "⌃ Control"]) {
    expect(html).toContain(`>${label}</option>`);
  }
  expect(html).toContain('value="shift" selected=""');
  expect(render(InstantModeModifier.Meta)).toContain('value="meta" selected=""');
});

test("the typing sounds switch reflects the saved preference", () => {
  const switchMarkup = (enabled: boolean) =>
    render(InstantModeModifier.Shift, enabled).match(/<input[^>]+aria-label="Typing sounds"[^>]+>/)?.[0];
  const off = switchMarkup(false);
  expect(off).toContain('aria-label="Typing sounds"');
  expect(off).not.toContain(' checked=""');
  expect(switchMarkup(true)).toContain(' checked=""');
});

test("Caps Lock and Space share one keycap at the start of a shortcut", () => {
  const activation = render(InstantModeModifier.Shift);
  expect(activation).toContain('class="caps-space-glyph"');
  expect(activation.match(/<kbd/g)).toHaveLength(2); // Activation and the example prefix.

  const shortcut = renderToString(<ShortcutKeys shortcut="caps_lock+spacebar 0 r" />);
  expect(shortcut).toContain('aria-label="Caps Lock + Space"');
  expect(shortcut.match(/<kbd/g)).toHaveLength(3);
  expect(shortcut.match(/>then<\/span>/g)).toHaveLength(2);
  expect(renderToString(<ShortcutKeys shortcut="cmd+space" />)).not.toContain("caps-space-glyph");
});

test("Control + Space activation is off until enabled", () => {
  const switchMarkup = (enabled: boolean) =>
    render(InstantModeModifier.Shift, false, enabled).match(
      /<input[^>]+aria-label="Control \+ Space activation"[^>]+>/,
    )?.[0];
  const off = switchMarkup(false);
  expect(off).toContain('role="switch"');
  expect(off).not.toContain(' checked=""');
  expect(switchMarkup(true)).toContain(' checked=""');
});
