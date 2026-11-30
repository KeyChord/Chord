import { afterAll, expect, test } from "bun:test";
import { renderToString } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@chord/com.npmjs.tanstack__react-query";
import { InstantModeModifier } from "@chord/dev.improve.chord.lib.typeshare";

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

function render(instantModeModifier: InstantModeModifier) {
  const client = new QueryClient();
  client.setQueryData(["tauri-observable-states"], { settings: { instantModeModifier } });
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
