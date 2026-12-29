import { useMutation, useQuery } from "@chord/com.npmjs.tanstack__react-query";
import { useNavigate } from "@chord/com.npmjs.tanstack__react-router";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import { desktopPlatform, usePermissionsState } from "@chord/dev.improve.chord.lib.state";
import { useEffect, useState } from "react";
import { DoneStep, useFinishOnboarding } from "#step-done";
import { type CreatedChord, FirstChordStep } from "#step-first-chord";
import { MoveStep } from "#step-move";
import { PermissionStep } from "#step-permission";
import { PracticeStep } from "#step-practice";
import { WelcomeStep } from "#step-welcome";

type Step = "welcome" | "permission" | "first-chord" | "practice" | "done";

/** The numbered steps after the welcome screen. */
const NUMBERED_STEPS: Step[] = ["permission", "first-chord", "practice"];

export function OnboardingPage() {
  const navigate = useNavigate();
  const info = useQuery({
    queryKey: ["onboarding-info"],
    queryFn: () => taurpc.getOnboardingInfo(),
    staleTime: Number.POSITIVE_INFINITY,
  });
  const { data: permissions } = usePermissionsState();
  const isGranted = permissions?.isAccessibilityEnabled === true;
  const [step, setStep] = useState<Step>("welcome");
  const [movePostponed, setMovePostponed] = useState(false);
  const [chord, setChord] = useState<CreatedChord>();
  const [beforeDone, setBeforeDone] = useState<Step>("welcome");
  const finishFrom = (current: Step) => {
    setBeforeDone(current);
    setStep("done");
  };

  // The grant happens in System Settings. Chord's state hears about it, and this moves along.
  useEffect(() => {
    if (step === "permission" && isGranted) setStep("first-chord");
  }, [step, isGranted]);

  const finish = useFinishOnboarding(() => void navigate({ to: "/settings/chords" }));
  const skip = useMutation({
    mutationFn: () => taurpc.setOnboardingComplete(true),
    onSettled: () => void navigate({ to: "/settings/general" }),
  });
  const skipSetup = () => {
    skip.mutate();
  };
  const numbers = (current: Step) => ({
    stepNumber: NUMBERED_STEPS.indexOf(current) + 1,
    stepCount: NUMBERED_STEPS.length,
  });

  if (info.isPending) return <div className="h-full w-full bg-background" />;
  if (info.data?.needsMoveToApplications && !movePostponed) {
    return <MoveStep onSkip={() => setMovePostponed(true)} />;
  }
  switch (step) {
    case "welcome":
      return (
        <WelcomeStep
          onContinue={() => setStep(isGranted ? "first-chord" : "permission")}
          onSkip={skipSetup}
        />
      );
    case "permission":
      if (desktopPlatform === "linux") {
        return (
          <div className="m-auto max-w-lg space-y-4 bg-background p-8">
            <h1 className="text-xl font-semibold">Enable Chord keyboard input</h1>
            <p>
              Use an X11 session and give your account access to the keyboard devices and
              /dev/uinput.
            </p>
            <p>
              <a
                className="underline"
                href="https://github.com/KeyChord/Chord#linux-and-windows"
                target="_blank"
                rel="noreferrer"
              >
                Linux setup instructions
              </a>
            </p>
            <button type="button" className="underline" onClick={skipSetup}>
              Skip setup
            </button>
          </div>
        );
      }
      return (
        <PermissionStep
          {...numbers("permission")}
          paneName={info.data?.accessibilityPaneName ?? "Accessibility"}
          mustBeAddedByHand={info.data?.mustBeAddedByHand ?? false}
          onBack={() => setStep("welcome")}
          onSkip={() => finishFrom("permission")}
        />
      );
    case "first-chord":
      return (
        <FirstChordStep
          {...numbers("first-chord")}
          // The permission step moves on by itself once the permission is granted.
          onBack={() => setStep(isGranted ? "welcome" : "permission")}
          onCreated={(created) => {
            setChord(created);
            setStep("practice");
          }}
          onSkip={() => finishFrom("first-chord")}
        />
      );
    case "practice":
      return (
        <PracticeStep
          {...numbers("practice")}
          sequence={chord?.sequence ?? ""}
          appName={chord?.appName ?? ""}
          onContinue={() => finishFrom("practice")}
        />
      );
    case "done":
      return (
        <DoneStep
          isPermissionGranted={isGranted}
          onBack={() => setStep(beforeDone)}
          onFinish={(startAtLogin) => finish.mutate(startAtLogin)}
        />
      );
  }
}
