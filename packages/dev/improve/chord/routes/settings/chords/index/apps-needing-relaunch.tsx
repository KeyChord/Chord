import { useMutation } from "@chord/com.npmjs.tanstack__react-query";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import { GroupCard } from "@chord/dev.improve.chord.components.ui.group-card";
import { desktopPlatform } from "@chord/dev.improve.chord.lib.state";
import type { DesktopAppMetadata } from "@chord/dev.improve.chord.lib.typeshare";
import { AppWindow } from "lucide-react";

/** The apps packages marked with `setAppNeedsRelaunch`, each with a button that relaunches it. */
export function AppsNeedingRelaunch({
  bundleIds,
  apps,
}: {
  bundleIds: string[];
  apps: Record<string, DesktopAppMetadata>;
}) {
  // Packages also mark apps that aren't installed, which a Mac has no metadata for.
  const shown =
    desktopPlatform === "macos" ? bundleIds.filter((bundleId) => apps[bundleId]) : bundleIds;
  if (shown.length === 0) return null;
  return (
    <div className="mac-card-list mb-5" role="list" aria-label="Apps that need a relaunch">
      {shown.map((bundleId) => (
        <AppNeedingRelaunch key={bundleId} bundleId={bundleId} app={apps[bundleId]} />
      ))}
    </div>
  );
}

function AppNeedingRelaunch({ bundleId, app }: { bundleId: string; app?: DesktopAppMetadata }) {
  // A failure shows as a toast.
  const relaunch = useMutation({ mutationFn: () => taurpc.relaunchApp(bundleId) });
  const name = app?.displayName?.trim() || bundleId;
  return (
    <div className="mac-section" role="listitem">
      <GroupCard
        icon={
          app?.iconDataUrl ? (
            <img src={app.iconDataUrl} alt="" />
          ) : (
            <AppWindow size={17} strokeWidth={1.6} />
          )
        }
        title={`${name} needs a relaunch`}
        subtitle={
          desktopPlatform === "macos"
            ? "One of your packages needs it to start again."
            : "One of your packages needs it to start again. Quit it, then open it."
        }
        actions={
          // Chord can quit and open other apps only on macOS.
          desktopPlatform === "macos" && (
            <button
              type="button"
              className="mac-button"
              aria-label={`Relaunch ${name}`}
              onClick={() => relaunch.mutate()}
              disabled={relaunch.isPending}
            >
              {relaunch.isPending ? "Relaunching…" : "Relaunch"}
            </button>
          )
        }
      />
    </div>
  );
}
