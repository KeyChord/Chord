import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import { createFileRoute, redirect } from "@tanstack/react-router";

export const Route = createFileRoute("/")({
  loader: async () => {
    const states = JSON.parse(await taurpc.getStates(["settings"]));
    throw redirect({ to: states.settings.isOnboardingComplete ? "/settings" : "/onboarding" });
  },
});
