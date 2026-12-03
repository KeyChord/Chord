import { desktopPlatform, useActivationKeys } from "@chord/dev.improve.chord.lib.state";
import { Button } from "@chord/dev.improve.chord.components.ui.button";
import { ArrowRight } from "lucide-react";
import { activationKeyName } from "@chord/dev.improve.chord.lib.state/activation-keys";
import { usesActivationKey } from "#first-chord";
import { Key, StartChordInstruction } from "#keyboard-map";
import { Instruction, StepLayout } from "#step-layout";

export function WelcomeStep({
  onContinue,
  onSkip,
}: {
  onContinue: () => void;
  onSkip: () => void;
}) {
  const activation = useActivationKeys();
  const push = activationKeyName(activation.push);
  const example =
    desktopPlatform === "macos" && !usesActivationKey("/s", activation)
      ? { sequence: "/s", result: "Safari opens." }
      : !usesActivationKey("0,", activation)
        ? { sequence: "0,", result: "Chord Settings opens." }
        : undefined;
  return (
    <StepLayout
      title="Welcome to Chord"
      description="Type a couple of letters to open an app or press a shortcut, from anywhere on your desktop."
      actions={
        <Button type="button" size="lg" onClick={onContinue}>
          Get Started
          <ArrowRight />
        </Button>
      }
      secondary={
        <Button type="button" variant="ghost" onClick={onSkip}>
          Skip Setup
        </Button>
      }
    >
      <div className="rounded-[12px] border border-black/[0.08] bg-black/[0.02] p-4 text-[13.5px] leading-[24px] text-foreground dark:border-white/10 dark:bg-white/[0.03]">
        <p className="mb-2 font-semibold">A chord looks like this:</p>
        <ol className="space-y-2">
          <Instruction number={1} state="current">
            <StartChordInstruction keys={activation} />
            {activation.leader && <> You can now release {activationKeyName(activation.leader)}.</>}
          </Instruction>
          <Instruction number={2} state="current">
            Keep holding {push} and type{" "}
            {example
              ? [...example.sequence].map((key) => <Key key={key}>{key}</Key>)
              : "the letters of a chord"}
            .
          </Instruction>
          <Instruction number={3} state="current">
            Let go of <Key>{push}</Key>.
          </Instruction>
        </ol>
        <p className="mt-2 text-muted-foreground">{example?.result ?? "The chord runs."}</p>
      </div>
      <p className="text-[13.5px] leading-[21px] text-muted-foreground">
        Setup takes about two minutes. We'll tell you what to click at every step, and by the end
        you'll have made a chord of your own.
      </p>
    </StepLayout>
  );
}
