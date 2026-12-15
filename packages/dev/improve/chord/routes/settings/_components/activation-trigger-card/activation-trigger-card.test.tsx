import { afterAll, expect, test } from "bun:test";
import { renderToString } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@chord/com.npmjs.tanstack__react-query";
import type { ActivationKeys } from "@chord/dev.improve.chord.lib.state/activation-keys";
import {
  CapsActivationMode,
  InstantModeModifier,
  type CapsActivation,
  type InstantActivation,
} from "@chord/dev.improve.chord.lib.typeshare";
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
  {
    typingSoundsEnabled = false,
    activationKeys,
    controlSpaceEnabled = false,
    capsActivation = { mode: CapsActivationMode.Automatic, windowMs: 750 },
    instantActivation = { enabled: false, requireKey: true },
  }: {
    typingSoundsEnabled?: boolean;
    activationKeys?: ActivationKeys;
    controlSpaceEnabled?: boolean;
    capsActivation?: CapsActivation;
    instantActivation?: InstantActivation;
  } = {},
) {
  const client = new QueryClient();
  client.setQueryData(["tauri-observable-states"], {
    settings: {
      instantModeModifier,
      typingSoundsEnabled,
      activationKeys,
      controlSpaceEnabled,
      capsActivation,
      instantActivation,
    },
  });
  client.setQueryData(["voice-over-uses-caps-lock"], true);
  return renderToString(
    <QueryClientProvider client={client}>
      <ActivationTriggerCard />
    </QueryClientProvider>,
  ).replaceAll("<!-- -->", "");
}

test("the Instant Mode key can be any modifier or one side of it and shows the saved one", () => {
  const html = render(InstantModeModifier.Shift);
  expect(html).toContain("Instant Mode key");
  for (const label of [
    "⌘ Right Command",
    "⌘ Left Command",
    "⌘ Command (either side)",
    "⇧ Shift (either side)",
    "⌥ Right Option",
    "⌃ Left Control",
  ]) {
    expect(html).toContain(`>${label}</option>`);
  }
  expect(html).toContain('value="shift" selected=""');
  expect(render(InstantModeModifier.Meta)).toContain('value="meta" selected=""');
  const right = render(InstantModeModifier.MetaRight);
  expect(right).toContain('value="meta-right" selected=""');
  expect(right).toContain("hold Right Command and every key you press runs at once");
});

test("the typing sounds switch reflects the saved preference", () => {
  const switchMarkup = (enabled: boolean) =>
    render(InstantModeModifier.Shift, { typingSoundsEnabled: enabled }).match(
      /<input[^>]+aria-label="Typing sounds"[^>]+>/,
    )?.[0];
  const off = switchMarkup(false);
  expect(off).toContain('aria-label="Typing sounds"');
  expect(off).not.toContain(' checked=""');
  expect(switchMarkup(true)).toContain(' checked=""');
});

test("Caps Lock and Space share one keycap at the start of a shortcut", () => {
  const activation = render(InstantModeModifier.Shift);
  expect(activation).toContain('class="caps-space-glyph"');
  expect(activation.match(/<kbd/g)).toHaveLength(1);

  const shortcut = renderToString(<ShortcutKeys shortcut="caps_lock+spacebar 0 r" />);
  expect(shortcut).toContain('aria-label="Caps Lock + Space"');
  expect(shortcut.match(/<kbd/g)).toHaveLength(3);
  expect(shortcut.match(/>then<\/span>/g)).toHaveLength(2);
  expect(renderToString(<ShortcutKeys shortcut="cmd+space" />)).not.toContain("caps-space-glyph");
});

test("Caps timing defaults to Automatic and shows the saved window for Caps Leader", () => {
  const defaultHtml = render(InstantModeModifier.Meta);
  expect(defaultHtml).toContain('value="automatic" selected=""');
  expect(defaultHtml).toMatch(/<input[^>]+id="caps-activation-window"[^>]+value="750"/);

  const timedHtml = render(InstantModeModifier.Meta, {
    activationKeys: { leader: "CapsLock", push: "KeyJ" },
    capsActivation: { mode: CapsActivationMode.Timed, windowMs: 350 },
  });
  expect(timedHtml).toContain('value="timed" selected=""');
  expect(timedHtml).toContain("How soon J must follow Caps Lock.");
  expect(timedHtml).toMatch(/<input[^>]+id="caps-activation-window"[^>]+value="350"/);
});

test("Hold hides the window and a different Leader hides the Caps preference", () => {
  const hold = render(InstantModeModifier.Meta, {
    capsActivation: { mode: CapsActivationMode.Hold, windowMs: 750 },
  });
  expect(hold).toContain('value="hold" selected=""');
  expect(hold).not.toContain('id="caps-activation-window"');
  expect(
    render(InstantModeModifier.Meta, { activationKeys: { leader: "ControlLeft", push: "Space" } }),
  ).not.toContain('id="caps-activation"');
});

test("Control + Space activation is off until enabled", () => {
  const switchMarkup = (enabled: boolean) =>
    render(InstantModeModifier.Shift, { controlSpaceEnabled: enabled }).match(
      /<input[^>]+aria-label="Control \+ Space activation"[^>]+>/,
    )?.[0];
  const off = switchMarkup(false);
  expect(off).toContain('role="switch"');
  expect(off).not.toContain(' checked=""');
  expect(switchMarkup(true)).toContain(' checked=""');
});

test("Control + Space is available only for the default Leader and Push pair", () => {
  const switchFor = (activationKeys: ActivationKeys) =>
    render(InstantModeModifier.Meta, { activationKeys, controlSpaceEnabled: true }).includes(
      'aria-label="Control + Space activation"',
    );

  expect(switchFor({ leader: "CapsLock", push: "Space" })).toBe(true);
  for (const keys of [
    { leader: "CapsLock", push: "KeyJ" },
    { leader: "ControlLeft", push: "Space" },
    { leader: null, push: "Space" },
  ]) {
    expect(switchFor(keys)).toBe(false);
  }
});

test("the labeled key selectors show saved physical codes and exclude the other role", () => {
  const html = render(InstantModeModifier.Meta, {
    activationKeys: { leader: "MetaRight", push: "KeyJ" },
  });
  const leader = html.match(/<select id="leader"[\s\S]*?<\/select>/)![0];
  const push = html.match(/<select id="push"[\s\S]*?<\/select>/)![0];
  expect(html).toMatch(/<label[^>]*for="leader"[^>]*>Leader key</);
  expect(html).toMatch(/<label[^>]*for="push"[^>]*>Push key</);
  expect(leader).toContain('value="MetaRight" selected="">Right Command');
  expect(leader).toContain('value="KeyJ" disabled=""');
  expect(push).toContain('value="KeyJ" selected="">J');
  expect(push).toContain('value="MetaRight" disabled=""');
  expect(push).not.toContain(">None<");
  for (const code of ["Space", "CapsLock", "ShiftRight", "Digit0", "F19", "Fn", "NumpadEnter"]) {
    expect(push).toContain('value="' + code + '"');
  }
  expect(push).not.toContain('value="F20"');
  expect(html).toContain("Hold Right Command, then press J.");
  expect(html).not.toContain("caps-space-glyph");
  expect(html).not.toContain("Open VoiceOver Utility");
});

test("activation is Leader + Push or a single Chord key", () => {
  const pair = render(InstantModeModifier.MetaRight);
  const checked = (html: string) =>
    html
      .match(/role="radiogroup"[\s\S]*?<\/div>/)![0]
      .match(/aria-checked="true"[^>]*>([^<]+)</)![1];
  expect(pair).toMatch(/aria-labelledby="activation-style-label"[^>]*role="radiogroup"/);
  expect(checked(pair)).toBe("Leader + Push");
  expect(pair).toContain('<select id="leader"');
  expect(pair).not.toContain(">None<");
  expect(pair).not.toContain('<select id="chord-key"');

  for (const keys of [{ leader: null, push: "MetaRight" }, { push: "MetaRight" }]) {
    const single = render(InstantModeModifier.Shift, { activationKeys: keys });
    expect(checked(single)).toBe("Chord key");
    const chordKey = single.match(/<select id="chord-key"[\s\S]*?<\/select>/)![0];
    expect(single).toMatch(/<label[^>]*for="chord-key"[^>]*>Chord key</);
    expect(chordKey).toContain('value="MetaRight" selected="">Right Command');
    expect(chordKey).not.toContain(">None<");
    expect(single).not.toContain('<select id="leader"');
    expect(single).not.toContain('<select id="push"');
    expect(single).toContain("Press Right Command. Keep holding Right Command while you type");
    expect(single).toContain("Right Command no longer does anything else.");
    expect(single).toMatch(/<kbd[^>]*title="Right Command"[^>]*>/);
    // Holding Shift as the Chord key goes down already starts in Instant Mode.
    expect(single).not.toContain("Start in Instant Mode");
    expect(single).not.toContain("Open VoiceOver Utility");
  }
  const tab = render(InstantModeModifier.Meta, { activationKeys: { leader: null, push: "Tab" } });
  expect(tab).toContain("Tab no longer does anything else.");
  const space = render(InstantModeModifier.Meta, {
    activationKeys: { leader: null, push: "Space" },
  });
  expect(space).toContain("Space no longer types or does anything else.");
  expect(render(InstantModeModifier.Meta)).toContain("Open VoiceOver Utility");
});

test("switching style picks Caps Lock + Space or a right-hand modifier the Instant Mode key leaves", async () => {
  const { activationKeysForStyle } =
    await import("@chord/dev.improve.chord.lib.state/activation-keys");
  expect(activationKeysForStyle("leaderPush", InstantModeModifier.MetaRight)).toEqual({
    leader: "CapsLock",
    push: "Space",
  });
  expect(activationKeysForStyle("chordKey", InstantModeModifier.Shift)).toEqual({
    leader: null,
    push: "MetaRight",
  });
  for (const modifier of [InstantModeModifier.MetaRight, InstantModeModifier.Meta]) {
    expect(activationKeysForStyle("chordKey", modifier).push).toBe("AltRight");
  }
});

test("settings explains which activation keys reach the focused app", () => {
  const html = render(InstantModeModifier.Meta, {
    activationKeys: { leader: "KeyJ", push: "Space" },
  });
  expect(html).toContain("Pressing J can type into the focused app as you start a chord.");
});

test("Instant Mode names the available side when activation uses its modifier", () => {
  const html = render(InstantModeModifier.Meta, {
    activationKeys: { leader: "MetaRight", push: "KeyJ" },
  });
  expect(html).toContain("hold Left Command");
  const both = render(InstantModeModifier.Shift, {
    activationKeys: {
      leader: "ShiftLeft",
      push: "ShiftRight",
    },
  });
  expect(both).toContain("Choose another key to use Instant Mode");
  // A one-sided key is either free or taken.
  expect(
    render(InstantModeModifier.MetaRight, {
      activationKeys: { leader: "MetaLeft", push: "KeyJ" },
    }),
  ).toContain("hold Right Command");
  expect(
    render(InstantModeModifier.MetaRight, {
      activationKeys: { leader: "MetaRight", push: "KeyJ" },
    }),
  ).toContain("Choose another key to use Instant Mode");
});

test("a chord can start in Instant Mode with the Instant Mode key and Push", () => {
  const switchMarkup = (html: string, label: string) =>
    html.match(new RegExp(`<input[^>]+aria-label="${label}"[^>]+>`))?.[0];
  const off = render(InstantModeModifier.Meta);
  expect(off).toContain("Start in Instant Mode with Command + Space");
  const offSwitch = switchMarkup(off, "Start in Instant Mode with Command \\+ Space");
  expect(offSwitch).toContain('role="switch"');
  expect(offSwitch).not.toContain(' checked=""');
  expect(off).not.toContain("Wait for a key");

  const on = render(InstantModeModifier.Meta, {
    instantActivation: { enabled: true, requireKey: true },
  });
  expect(switchMarkup(on, "Start in Instant Mode with Command \\+ Space")).toContain(' checked=""');
  expect(switchMarkup(on, "Wait for a key")).toContain(' checked=""');
  expect(on).toContain("gets Command + Space as usual, so Spotlight still opens.");

  const shift = render(InstantModeModifier.Shift, {
    instantActivation: { enabled: true, requireKey: false },
  });
  expect(shift).toContain("Start in Instant Mode with Shift + Space");
  expect(switchMarkup(shift, "Wait for a key")).toContain('role="switch"');
  expect(switchMarkup(shift, "Wait for a key")).not.toContain(' checked=""');
  expect(shift).not.toContain("Spotlight");

  // Right Command leaves Left Command + Space to Spotlight.
  const right = render(InstantModeModifier.MetaRight, {
    instantActivation: { enabled: true, requireKey: true },
  });
  expect(right).toContain("Start in Instant Mode with Right Command + Space");
  expect(right).toContain("Left Command + Space reaches the focused app as usual.");
  expect(right).toContain("gets Right Command + Space as usual, so Spotlight still opens.");
  expect(off).not.toContain("reaches the focused app as usual");

  // Push has to be a key of its own.
  for (const activationKeys of [
    { leader: null, push: "CapsLock" },
    { leader: "KeyJ", push: "MetaLeft" },
  ]) {
    expect(render(InstantModeModifier.Meta, { activationKeys })).not.toContain(
      "Start in Instant Mode",
    );
  }
});
