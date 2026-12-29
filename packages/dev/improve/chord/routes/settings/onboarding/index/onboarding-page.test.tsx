import { expect, test } from "bun:test";
import { QueryClient, QueryClientProvider } from "@chord/com.npmjs.tanstack__react-query";
import { renderToString } from "react-dom/server";
import type { ActivationKeys } from "@chord/dev.improve.chord.lib.state/activation-keys";
import { initialPractice } from "#practice";
import { stubWindow } from "@chord/dev.improve.chord.lib.state/test-window";

stubWindow();
const { PermissionStep } = await import("#step-permission");
const { PracticeView } = await import("#step-practice");
const { WelcomeStep } = await import("#step-welcome");
const { DoneStep } = await import("#step-done");
const { MoveStep } = await import("#step-move");
const { AppTile, ChordKeysPanel, loadAppIcon } = await import("#step-first-chord");

function render(node: React.ReactNode, activationKeys?: ActivationKeys) {
  const client = new QueryClient();
  client.setQueryData(["tauri-state:settings"], { settings: { activationKeys } });
  return renderToString(
    <QueryClientProvider client={client}>{node}</QueryClientProvider>,
  ).replaceAll("<!-- -->", "");
}

test("the permission step uses the name of the page macOS actually shows", () => {
  const html = render(
    <PermissionStep
      paneName="Device Control and Data Access"
      mustBeAddedByHand={false}
      stepNumber={1}
      stepCount={3}
      onSkip={() => {}}
    />,
  );
  expect(html).toContain("Device Control and Data Access");
  expect(html).toContain("Open System Settings");
  expect(html).toContain("Modify Settings");
});

test("where macOS leaves Chord off the page, the permission step says how to add it", () => {
  const html = render(
    <PermissionStep
      paneName="System &amp; App Protection Override"
      mustBeAddedByHand
      stepNumber={1}
      stepCount={3}
      onSkip={() => {}}
    />,
  );
  expect(html).toContain("Recently Requested");
  expect(html).toContain("Override System Protections");
  expect(html).not.toContain("turn on the switch");
});

test("offering to move Chord explains why and what to click", () => {
  const html = render(<MoveStep onSkip={() => {}} />);
  expect(html).toContain("Move to Applications");
  expect(html).toContain("stop working");
});

test("practice starts by showing where caps lock and space are", () => {
  const html = render(<PracticeView progress={initialPractice} sequence="/s" appName="Safari" />);
  expect(html).toContain("Caps Lock");
  expect(html).toContain("Still holding Space");
  expect(html).toMatch(/data-key="CapsLock"[^>]*class="[^"]*bg-primary/);
  expect(html).toMatch(/data-key="Space"[^>]*class="[^"]*bg-primary/);
});

test("practice highlights the next keys and shows them being pressed", () => {
  const html = render(
    <PracticeView
      progress={{ ...initialPractice, inChordMode: true, typed: "/" }}
      sequence="/s"
      appName="Safari"
    />,
  );
  expect(html).toMatch(/data-key="Slash"[^>]*data-pressed="true"/);
  expect(html).toMatch(/data-key="KeyS"[^>]*class="[^"]*bg-primary/);
  expect(html).toContain("typed: ");
});

test("practice explains letting go of space too soon", () => {
  const html = render(
    <PracticeView
      progress={{ ...initialPractice, hint: "released-too-soon" }}
      sequence="/s"
      appName="Safari"
    />,
  );
  expect(html).toContain("let go of Space before typing");
});

test("practice explains typing something else", () => {
  const html = render(
    <PracticeView
      progress={{ ...initialPractice, typed: "/x", hint: "wrong-keys" }}
      sequence="/s"
      appName="Safari"
    />,
  );
  expect(html).toContain("/x");
  expect(html).toContain("/s");
});

test("practice does not call the right keys wrong when the chord could not run", () => {
  const html = render(
    <PracticeView
      progress={{
        ...initialPractice,
        typed: "/s",
        attempted: "/s",
        hint: "did-not-run",
        error: "No chord found",
      }}
      sequence="/s"
      appName="Safari"
    />,
  );
  expect(html).toContain("correctly");
  expect(html).toContain("No chord found");
  expect(html).not.toContain("No harm done");
});

const keysPanel = {
  appName: "Todoist",
  keys: "t",
  isAllowing: false,
  onKeysChange: () => {},
  onAllowFolder: () => {},
};

test("a letter another chord uses names that chord and asks for a different one", () => {
  const conflict = {
    packageName: "p",
    chordsFilePathslug: "f",
    chord: { name: "Terminal" },
  } as never;
  const html = render(<ChordKeysPanel {...keysPanel} conflict={conflict} />);
  expect(html).toContain("/t");
  expect(html).toContain("already used by");
  expect(html).toContain("Terminal");
  expect(html).toContain("different letter");
});

test("a free letter shows no conflict", () => {
  expect(render(<ChordKeysPanel {...keysPanel} />)).not.toContain("already used by");
});

test("a chords folder Chord may not use explains why and offers to allow it", () => {
  const blockedFolder = {
    name: "default",
    path: "/Users/me/.chord/packages/default",
    identity: "id",
    approved: false,
  };
  const html = render(<ChordKeysPanel {...keysPanel} blockedFolder={blockedFolder} />);
  expect(html).toContain("/Users/me/.chord/packages/default");
  expect(html).toContain("wouldn&#x27;t run");
  expect(html).toContain("can run code on your computer");
  expect(html).toContain("Allow This Folder");
});

test("an app keeps its place with a placeholder until its icon arrives", () => {
  const app = { bundleId: "com.apple.Safari", name: "Safari", inDock: true };
  const tile = (icon?: string | null) => {
    const client = new QueryClient();
    if (icon !== undefined) client.setQueryData(["app-icon", app.bundleId], icon);
    return renderToString(
      <QueryClientProvider client={client}>
        <AppTile app={app} selected={false} onSelect={() => {}} />
      </QueryClientProvider>,
    );
  };
  expect(tile()).toMatch(/<div class="size-10 /);
  expect(tile("data:image/png;base64,AA==")).toMatch(/<img src="data:image[^>]*class="size-10 /);
  // Linux, Windows, and an app that was removed after the list was made.
  expect(tile(null)).toBe(tile());
});

test("icons are asked for one at a time, and not once they are no longer shown", async () => {
  const asked: string[] = [];
  let active = 0;
  let mostAtOnce = 0;
  Object.assign(globalThis.window, {
    __TAURI_INTERNALS__: {
      invoke: async (_command: string, args: Record<string, unknown>) => {
        const [bundleId] = Object.values(args);
        asked.push(String(bundleId));
        mostAtOnce = Math.max(mostAtOnce, ++active);
        await Promise.resolve();
        active--;
        return `icon of ${String(bundleId)}`;
      },
    },
  });
  const shown = new AbortController();
  const searchedAway = new AbortController();
  const first = loadAppIcon("first", shown.signal);
  const second = loadAppIcon("second", searchedAway.signal);
  const third = loadAppIcon("third", shown.signal);
  searchedAway.abort();
  await expect(second).rejects.toThrow();
  expect(await first).toBe("icon of first");
  expect(await third).toBe("icon of third");
  expect(asked).toEqual(["first", "third"]);
  expect(mostAtOnce).toBe(1);
});

test("practice celebrates the chord running", () => {
  const html = render(
    <PracticeView progress={{ ...initialPractice, ran: true }} sequence="/s" appName="Safari" />,
  );
  expect(html).toContain("opened Safari");
});

test("each step after the welcome screen offers a way back", () => {
  const steps = { stepNumber: 1, stepCount: 3, onBack: () => {}, onSkip: () => {} };
  expect(
    render(<PermissionStep {...steps} paneName="Accessibility" mustBeAddedByHand={false} />),
  ).toContain("Back</button>");
  expect(render(<DoneStep isPermissionGranted onBack={() => {}} onFinish={() => {}} />)).toContain(
    "Back</button>",
  );
  expect(render(<WelcomeStep onContinue={() => {}} onSkip={() => {}} />)).not.toContain(
    "Back</button>",
  );
});

test("finishing without the permission warns that chords will not work", () => {
  expect(render(<DoneStep isPermissionGranted={false} onFinish={() => {}} />)).toContain(
    "won&#x27;t work",
  );
  expect(render(<DoneStep isPermissionGranted onFinish={() => {}} />)).not.toContain(
    "won&#x27;t work",
  );
});

test("the onboarding recap prefixes the settings chord with Caps Lock and Space", () => {
  const html = render(<DoneStep isPermissionGranted onFinish={() => {}} />);
  expect(html).toContain('aria-label="Caps Lock + Space"');
});

test("welcome, practice and recap follow the ordered physical binding", () => {
  const keys = { leader: "AltRight", push: "F19" };
  const welcome = render(<WelcomeStep onContinue={() => {}} onSkip={() => {}} />, keys);
  const practice = render(
    <PracticeView progress={initialPractice} sequence="/s" appName="Safari" />,
    keys,
  );
  const done = render(<DoneStep isPermissionGranted onFinish={() => {}} />, keys);
  for (const html of [welcome, practice, done]) {
    expect(html).toMatch(
      /Hold <kbd[^>]*>Right Option<\/kbd>, then press and hold <kbd[^>]*>F19<\/kbd>/,
    );
    expect(html).not.toContain("caps-space-glyph");
  }
  expect(practice).toMatch(/data-key="AltRight"[^>]*class="[^"]*bg-primary/);
  expect(practice).toMatch(/data-key="F19"[^>]*class="[^"]*bg-primary/);
  expect(done).toContain("Right Option + F19");
});

test("practice with a custom Leader highlights both keys and retries the same gesture", () => {
  const keys = { leader: "F5", push: "Digit8" };
  const practicing = render(
    <PracticeView
      progress={{ ...initialPractice, inChordMode: true }}
      sequence="/s"
      appName="Safari"
    />,
    keys,
  );
  expect(practicing).toMatch(/Hold <kbd[^>]*>F5<\/kbd>, then press and hold <kbd[^>]*>8<\/kbd>/);
  expect(practicing).toMatch(/data-key="Digit8"[^>]*data-pressed="true"/);
  expect(practicing).toContain("You can now release F5.");
  expect(practicing).not.toContain("tap Caps Lock");
  const retry = render(
    <PracticeView
      progress={{ ...initialPractice, hint: "released-too-soon" }}
      sequence="/s"
      appName="Safari"
    />,
    keys,
  );
  expect(retry).toContain("let go of 8 before typing.");
  expect(retry).toContain("Keep holding 8");
});

test("setup skips examples that would require typing an activation key", () => {
  const keys = { push: "KeyS", leader: "Digit0" };
  const welcome = render(<WelcomeStep onContinue={() => {}} onSkip={() => {}} />, keys);
  expect(welcome).toContain("the letters of a chord");
  const done = render(<DoneStep isPermissionGranted onFinish={() => {}} />, keys);
  expect(done).toContain("Click the Chord icon");
  expect(done).not.toContain("Use the chord");
  expect(render(<ChordKeysPanel {...keysPanel} activation={keys} keys="s" />)).toContain(
    "Choose letters you don&#x27;t use to start a chord",
  );
});
