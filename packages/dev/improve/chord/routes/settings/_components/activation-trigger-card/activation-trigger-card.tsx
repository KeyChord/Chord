import { useMutation, useQuery } from "@chord/com.npmjs.tanstack__react-query";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import { Button } from "@chord/dev.improve.chord.components.ui.button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@chord/dev.improve.chord.components.ui.card";
import { Label } from "@chord/dev.improve.chord.components.ui.label";
import { Select } from "@chord/dev.improve.chord.components.ui.select";
import { Switch } from "@chord/dev.improve.chord.components.ui.switch";
import { desktopPlatform, useSettingsState } from "@chord/dev.improve.chord.lib.state";
import {
  INSTANT_MODE_MODIFIERS,
  instantModeModifierLabel,
} from "@chord/dev.improve.chord.lib.state/instant-mode-modifier";
import {
  CapsActivationMode,
  type InstantModeModifier,
  type CapsActivation,
} from "@chord/dev.improve.chord.lib.typeshare";
import { ActivationShortcutKeys } from "@chord/dev.improve.chord.routes.settings._components.shortcut-keys";
import {
  ACTIVATION_KEY_GROUPS,
  DEFAULT_ACTIVATION_KEYS,
  activationKeyName,
  activationKeysLabel,
  availableInstantModeKey,
  isPrintableActivationKey,
  type ActivationKeys,
} from "@chord/dev.improve.chord.lib.state/activation-keys";
import { TriangleAlert } from "lucide-react";
import { useState } from "react";

export function ActivationTriggerCard() {
  const settings = useSettingsState().data;
  const current = settings?.activationKeys ?? DEFAULT_ACTIVATION_KEYS;
  const save = useMutation({
    mutationFn: ({ leader, push }: ActivationKeys) => taurpc.setActivationKeys(leader, push),
    meta: { inlineError: true },
  });
  const shown = save.isPending ? save.variables : current;
  const leader = activationKeyName(shown.leader);
  const push = activationKeyName(shown.push);
  const disabled = !settings || save.isPending;
  return (
    <Card size="sm">
      <CardHeader>
        <CardTitle>Keyboard Shortcuts</CardTitle>
        <CardDescription>Start a chord from anywhere on your computer.</CardDescription>
      </CardHeader>
      <CardContent className="preference-group">
        <div className="preference-row">
          <div className="min-w-0">
            <p className="preference-label">Start a chord</p>
            <p className="preference-description">
              Hold {leader}, then press {push}. You can now release {leader}. Keep holding {push}{" "}
              while you type the chord, then release it to run.
            </p>
          </div>
          <div className="shrink-0">
            <ActivationShortcutKeys label={activationKeysLabel(shown)} />
          </div>
        </div>
        <ActivationKeyRow
          roleName="leader"
          keys={shown}
          disabled={disabled}
          onChange={(value) => save.mutate({ leader: value, push: shown.push })}
        >
          Hold before pressing Push.
          {shown.leader !== "CapsLock" &&
            (isPrintableActivationKey(shown.leader) ? (
              <> Pressing {leader} can type into the focused app as you start a chord.</>
            ) : (
              <> The focused app also receives {leader}.</>
            ))}
        </ActivationKeyRow>
        <ActivationKeyRow
          roleName="push"
          keys={shown}
          disabled={disabled}
          onChange={(push) => save.mutate({ leader: shown.leader, push })}
        >
          Hold throughout the chord. Releasing this key runs it.
        </ActivationKeyRow>
        {save.isError && (
          <p role="alert" className="preference-description">
            Couldn’t save the activation keys.
          </p>
        )}
        {shown.leader === "CapsLock" && settings?.capsActivation && (
          <CapsActivationRows preference={settings.capsActivation} push={push} />
        )}
        {shown.leader === DEFAULT_ACTIVATION_KEYS.leader &&
          shown.push === DEFAULT_ACTIVATION_KEYS.push && <ControlSpaceRow />}
        <InstantModeKeyRow activation={shown} />
        <TypingSoundsRow />
        {desktopPlatform === "macos" &&
          (current.leader === "CapsLock" || current.push === "CapsLock") && <VoiceOverWarning />}
      </CardContent>
    </Card>
  );
}

function ActivationKeyRow({
  roleName,
  keys,
  disabled,
  onChange,
  children,
}: {
  roleName: "leader" | "push";
  keys: ActivationKeys;
  disabled: boolean;
  onChange: (value: string) => void;
  children: React.ReactNode;
}) {
  const other = roleName === "leader" ? keys.push : keys.leader;
  const label = { leader: "Leader key", push: "Push key" }[roleName];
  return (
    <div className="preference-row">
      <div className="min-w-0 flex-1">
        <Label htmlFor={roleName} className="preference-label">
          {label}
        </Label>
        <p id={roleName + "-description"} className="preference-description">
          {children}
        </p>
      </div>
      <select
        id={roleName}
        className="mac-popup"
        aria-describedby={roleName + "-description"}
        value={keys[roleName]}
        disabled={disabled}
        onChange={(event) => onChange(event.currentTarget.value)}
      >
        {ACTIVATION_KEY_GROUPS.map(({ label, codes }) => (
          <optgroup key={label} label={label}>
            {codes.map((code) => (
              <option key={code} value={code} disabled={other === code}>
                {activationKeyName(code)}
              </option>
            ))}
          </optgroup>
        ))}
      </select>
    </div>
  );
}

const instantModeKeyOptions = INSTANT_MODE_MODIFIERS.map((modifier) => ({
  value: modifier,
  label: instantModeModifierLabel(modifier),
}));

/** Saves on change, like a native preference; it applies from the next chord. */
function InstantModeKeyRow({ activation }: { activation: ActivationKeys }) {
  const current = useSettingsState().data?.instantModeModifier;
  const save = useMutation({
    mutationFn: (modifier: InstantModeModifier) => taurpc.setInstantModeModifier(modifier),
  });
  if (current === undefined) return null;
  const shown = save.isPending && save.variables ? save.variables : current;
  const key = availableInstantModeKey(shown, activation);
  const leader = activationKeyName(activation.leader);
  const push = activationKeyName(activation.push);

  return (
    <div className="preference-row">
      <div className="min-w-0 flex-1">
        <Label htmlFor="instant-mode-key" className="preference-label">
          Instant Mode key
        </Label>
        <p id="instant-mode-key-description" className="preference-description">
          {key ? (
            <>
              Hold {leader} and press {key}, or press {key} during a chord, and every key you press
              while holding {key} runs at once. Hold {push} to type several keys, which run when you
              release it. A symbol typed first, such as -, stays in front of each key. To keep more
              keys in front, release {key} while holding {push} and press it again. Releasing {key}{" "}
              ends the chord.
            </>
          ) : (
            "Activation already uses this key. Choose another key to use Instant Mode."
          )}
        </p>
      </div>
      <Select
        id="instant-mode-key"
        aria-describedby="instant-mode-key-description"
        value={shown}
        options={instantModeKeyOptions}
        disabled={save.isPending}
        onValueChange={(value) => {
          save.mutate(value as InstantModeModifier);
        }}
      />
    </div>
  );
}

const capsActivationModes = [
  { value: CapsActivationMode.Automatic, label: "Automatic" },
  { value: CapsActivationMode.Hold, label: "Hold Caps Lock" },
  { value: CapsActivationMode.Timed, label: "Allow a timed tap" },
];

function CapsActivationRows({ preference, push }: { preference: CapsActivation; push: string }) {
  const save = useMutation({
    mutationFn: ({ mode, windowMs }: CapsActivation) => taurpc.setCapsActivation(mode, windowMs),
    meta: { inlineError: true },
  });
  const shown = save.isPending ? save.variables : preference;
  const [draft, setDraft] = useState<string | null>(null);
  const windowMs = draft === null ? shown.windowMs : Number(draft);
  const valid = Number.isInteger(windowMs) && windowMs >= 1 && windowMs <= 5000;

  return (
    <>
      <div className="preference-row">
        <div className="min-w-0 flex-1">
          <Label htmlFor="caps-activation" className="preference-label">
            Caps Lock activation
          </Label>
          <p id="caps-activation-description" className="preference-description">
            Automatic uses the timing window when the keyboard sends only a Caps Lock toggle. Allow
            a timed tap to use the window on any keyboard.
          </p>
          {save.isError && (
            <p role="alert" className="text-xs text-destructive">
              Couldn’t save Caps Lock activation.
            </p>
          )}
        </div>
        <Select
          id="caps-activation"
          aria-describedby="caps-activation-description"
          options={capsActivationModes}
          value={shown.mode}
          disabled={save.isPending}
          onValueChange={(mode) => save.mutate({ ...shown, mode: mode as CapsActivationMode })}
        />
      </div>
      {shown.mode !== CapsActivationMode.Hold && (
        <div className="preference-row">
          <div className="min-w-0 flex-1">
            <Label htmlFor="caps-activation-window" className="preference-label">
              Activation window (ms)
            </Label>
            <p id="caps-activation-window-description" className="preference-description">
              How soon {push} must follow Caps Lock. Enter 1 to 5000 milliseconds.
            </p>
          </div>
          <input
            id="caps-activation-window"
            className="mac-field w-24 shrink-0"
            aria-describedby="caps-activation-window-description"
            aria-invalid={!valid}
            type="number"
            min={1}
            max={5000}
            step={1}
            value={draft ?? shown.windowMs}
            disabled={save.isPending}
            onChange={(event) => setDraft(event.currentTarget.value)}
            onBlur={() => {
              if (!valid) return;
              setDraft(null);
              if (windowMs !== shown.windowMs) save.mutate({ ...shown, windowMs });
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter") event.currentTarget.blur();
              if (event.key === "Escape") setDraft(null);
            }}
          />
        </div>
      )}
    </>
  );
}

function ControlSpaceRow() {
  const settings = useSettingsState().data;
  const save = useMutation({
    mutationFn: taurpc.setControlSpaceEnabled,
    meta: { inlineError: true },
  });
  if (!settings || desktopPlatform !== "macos") return null;
  const enabled = settings.controlSpaceEnabled;
  return (
    <div className="preference-row">
      <div className="min-w-0">
        <Label htmlFor="control-space" className="preference-label">
          Control + Space activation
        </Label>
        <p id="control-space-description" className="preference-description">
          Also start a chord with Control + Space.
        </p>
        {save.isError && (
          <p role="alert" className="text-xs text-destructive">
            Couldn’t save the Control + Space setting.
          </p>
        )}
      </div>
      <Switch
        id="control-space"
        aria-label="Control + Space activation"
        aria-describedby="control-space-description"
        checked={save.isPending ? (save.variables ?? enabled) : enabled}
        disabled={save.isPending}
        onCheckedChange={(checked) => save.mutate(checked)}
      />
    </div>
  );
}

function TypingSoundsRow() {
  const settings = useSettingsState().data;
  const save = useMutation({
    mutationFn: taurpc.setTypingSoundsEnabled,
    meta: { inlineError: true },
  });
  if (!settings) return null;
  const enabled = settings.typingSoundsEnabled;

  return (
    <div className="preference-row">
      <div className="min-w-0 flex-1">
        <Label htmlFor="typing-sounds" className="preference-label">
          Typing sounds
        </Label>
        <p id="typing-sounds-description" className="preference-description">
          Play a quiet keyboard click as you type a chord.
        </p>
        {save.isError && (
          <p role="alert" className="preference-description">
            Couldn’t save the typing sounds setting.
          </p>
        )}
      </div>
      <Switch
        id="typing-sounds"
        aria-label="Typing sounds"
        aria-describedby="typing-sounds-description"
        checked={save.isPending ? (save.variables ?? enabled) : enabled}
        disabled={save.isPending}
        onCheckedChange={(checked) => save.mutate(checked)}
      />
    </div>
  );
}

/** VoiceOver can't use the Caps Lock key as its modifier while Chord owns the key. */
function VoiceOverWarning() {
  const { data: usesCapsLock } = useQuery({
    queryKey: ["voice-over-uses-caps-lock"],
    queryFn: () => taurpc.voiceOverUsesCapsLock(),
    // VoiceOver doesn't announce setting changes; check again when the user returns.
    refetchOnWindowFocus: "always",
  });
  const openUtilityMutation = useMutation({
    mutationFn: () => taurpc.openVoiceOverUtility(),
  });

  if (usesCapsLock !== true) {
    return null;
  }

  return (
    <div className="flex items-center justify-between gap-3 rounded-lg border border-foreground/20 bg-foreground/5 px-3 py-2">
      <div className="flex min-w-0 gap-2">
        <TriangleAlert className="mt-0.5 size-4 shrink-0 text-foreground" />
        <div className="min-w-0">
          <p className="font-medium">VoiceOver can't use Caps Lock</p>
          <p className="text-xs text-muted-foreground">
            Chord takes over the Caps Lock key, so it no longer works as the VoiceOver modifier. In
            VoiceOver Utility, set the VoiceOver modifier to Control-Option.
          </p>
        </div>
      </div>
      <Button
        type="button"
        variant="outline"
        size="sm"
        className="shrink-0"
        onClick={() => {
          openUtilityMutation.mutate();
        }}
        disabled={openUtilityMutation.isPending}
      >
        {openUtilityMutation.isPending ? "Opening…" : "Open VoiceOver Utility"}
      </Button>
    </div>
  );
}
