import { afterAll, expect, test } from "bun:test";
import { renderToString } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@chord/com.npmjs.tanstack__react-query";

const previousWindow = globalThis.window;
globalThis.window = {
  Proxy,
  navigator: { userAgent: "Macintosh" },
  screen: {},
} as unknown as Window & typeof globalThis;
const { SettingsExperimentsPage } = await import("#settings-experiments-page");
afterAll(() => {
  globalThis.window = previousWindow;
});

function betaSwitch(betaUpdatesEnabled: boolean) {
  const client = new QueryClient();
  for (const [id, value] of Object.entries({ settings: { betaUpdatesEnabled } })) {
    client.setQueryData([`tauri-state:${id}`], { [id]: value });
  }
  const html = renderToString(
    <QueryClientProvider client={client}>
      <SettingsExperimentsPage />
    </QueryClientProvider>,
  );
  return html.match(/<input[^>]+aria-label="Beta updates"[^>]+>/)?.[0];
}

test("the beta updates switch reflects the saved preference", () => {
  const off = betaSwitch(false);
  expect(off).toContain('aria-label="Beta updates"');
  expect(off).not.toContain(' checked=""');
  expect(off).not.toContain(" disabled");
  expect(betaSwitch(true)).toContain(' checked=""');
});
