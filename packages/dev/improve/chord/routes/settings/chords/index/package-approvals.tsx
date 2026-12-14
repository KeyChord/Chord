import { useMutation } from "@chord/com.npmjs.tanstack__react-query";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@chord/dev.improve.chord.components.ui.alert-dialog";
import { Button } from "@chord/dev.improve.chord.components.ui.button";
import type { ThirdPartyPackage } from "@chord/dev.improve.chord.lib.typeshare";
import { GroupCard } from "@chord/dev.improve.chord.components.ui.group-card";
import { ShieldAlert } from "lucide-react";

const PACKAGE_CODE_WARNING =
  "Chord scripts and native add-ons can run arbitrary code with your account permissions. Only approve packages you trust or whose code you have reviewed.";

/** `~/.chord/packages/…` for a path in the package store, so the row reads the way it's typed. */
export function displayPackagePath(path: string) {
  return path.replace(/^.*?[\\/]\.chord[\\/]packages[\\/]/, "~/.chord/packages/");
}

/** Approves or revokes packages; one reload covers the whole batch. */
export function useSetApprovals() {
  return useMutation({
    mutationFn: ({ targets, approved }: { targets: ThirdPartyPackage[]; approved: boolean }) =>
      taurpc.setPackageApprovals(
        targets.map((pkg) => pkg.identity),
        approved,
      ),
  });
}

export function ApproveDialog({
  packages,
  label,
  ariaLabel,
}: {
  packages: ThirdPartyPackage[];
  label: string;
  ariaLabel?: string;
}) {
  const { mutate: setApprovals, isPending } = useSetApprovals();
  const single = packages.length === 1 ? packages[0] : undefined;
  return (
    <AlertDialog>
      <Button
        size="sm"
        variant="outline"
        className="mac-button"
        disabled={isPending}
        aria-label={ariaLabel}
      >
        {isPending ? "Approving…" : label}
      </Button>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>
            Approve {single ? single.name : `${packages.length} packages`}?
          </AlertDialogTitle>
          <AlertDialogDescription>{PACKAGE_CODE_WARNING}</AlertDialogDescription>
        </AlertDialogHeader>
        <ul className="my-3 max-h-60 space-y-2 overflow-y-auto">
          {packages.map((pkg) => (
            <li key={pkg.identity}>
              {!single && <span className="block wrap-break-word text-sm">{pkg.name}</span>}
              <code className="block wrap-anywhere text-xs text-muted-foreground">{pkg.path}</code>
            </li>
          ))}
        </ul>
        <p className="text-sm text-muted-foreground">
          Approval enables {single ? "this package" : "these packages"} immediately and stays in
          effect until you revoke it.
        </p>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction
            disabled={isPending}
            onClick={() => setApprovals({ targets: packages, approved: true })}
          >
            Approve and Enable
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

/**
 * Above the packages while more than one waits for review, such as the packages of a monorepo
 * just linked into `~/.chord/packages`, so they can be approved together.
 */
export function PendingApprovals({ packages }: { packages: ThirdPartyPackage[] }) {
  if (packages.length < 2) return null;
  return (
    <div className="mac-section mac-pending-approvals">
      <GroupCard
        className="mac-group-warning"
        icon={<ShieldAlert size={17} strokeWidth={1.7} />}
        title={<span role="status">{packages.length} packages await approval</span>}
        subtitle="Their code runs with your permissions. Approve only packages you trust."
        actions={<ApproveDialog packages={packages} label="Approve All…" />}
      />
    </div>
  );
}
