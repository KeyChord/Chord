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
import type { InstantModeModifier } from "@chord/dev.improve.chord.lib.typeshare";
import { ShortcutKeys } from "@chord/dev.improve.chord.routes.settings._components.shortcut-keys";
import { TriangleAlert } from "lucide-react";

export function ActivationTriggerCard() {
  return (
    <Card size="sm">
      <CardHeader>
        <CardTitle>Keyboard Shortcuts</CardTitle>
        <CardDescription>Start a chord from anywhere on your Mac.</CardDescription>
      </CardHeader>
      <CardContent className="preference-group">
        <div className="preference-row">
          <div className="min-w-0">
            <p className="preference-label">Start a chord</p>
            <p className="preference-description">
              Press caps lock and space together, and keep holding space while you type.
            </p>
          </div>
          <div className="shrink-0">
            <ShortcutKeys shortcut="capsLock+space" />
          </div>
        </div>
        <ControlSpaceRow />
        <InstantModeKeyRow />
        <TypingSoundsRow />
        <VoiceOverWarning />
      </CardContent>
    </Card>
  );
}

const instantModeKeyOptions = INSTANT_MODE_MODIFIERS.map((modifier) => ({
  value: modifier,
  label: instantModeModifierLabel(modifier),
}));

/** Saves on change, like a native preference; it applies from the next chord. */
function InstantModeKeyRow() {
  const current = useSettingsState().data?.instantModeModifier;
  const save = useMutation({
    mutationFn: (modifier: InstantModeModifier) => taurpc.setInstantModeModifier(modifier),
  });
  if (current === undefined) return null;
  const shown = save.isPending && save.variables ? save.variables : current;

  return (
    <div className="preference-row">
      <div className="min-w-0 flex-1">
        <Label htmlFor="instant-mode-key" className="preference-label">
          Instant Mode key
        </Label>
        <p id="instant-mode-key-description" className="preference-description">
          After a global prefix such as <kbd className="font-mono">-</kbd>, hold this key and every key you press runs
          at once. Release it to type several keys, then press it again to run them.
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

function ControlSpaceRow() {
  const settings = useSettingsState().data;
  const save = useMutation({ mutationFn: taurpc.setControlSpaceEnabled });
  if (!settings || desktopPlatform !== "macos") return null;
  const enabled = settings.controlSpaceEnabled;
  return (
    <div className="preference-row">
      <div className="min-w-0">
        <Label htmlFor="control-space" className="preference-label">
          Control + Space activation
        </Label>
        <p id="control-space-description" className="preference-description">
          Also start a chord with Control + Space. To use the Caps key in Jump Desktop,
          map Caps Lock to Control in the iPad’s Hardware Keyboard settings.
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
        checked={save.isPending ? save.variables ?? enabled : enabled}
        disabled={save.isPending}
        onCheckedChange={(checked) => save.mutate(checked)}
      />
    </div>
  );
}

function TypingSoundsRow() {
  const settings = useSettingsState().data;
  const save = useMutation({ mutationFn: taurpc.setTypingSoundsEnabled });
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
        checked={save.isPending ? save.variables ?? enabled : enabled}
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
