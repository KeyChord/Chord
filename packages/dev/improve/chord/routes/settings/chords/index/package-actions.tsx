import { useMutation } from "@chord/com.npmjs.tanstack__react-query";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import { Button } from "@chord/dev.improve.chord.components.ui.button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
} from "@chord/dev.improve.chord.components.ui.dropdown-menu";
import { toast } from "@chord/dev.improve.chord.components.ui.toast";
import type { GitRepo, ThirdPartyPackage } from "@chord/dev.improve.chord.lib.typeshare";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Ellipsis, ExternalLink, FlaskConical, ShieldOff, Trash2 } from "lucide-react";
import { useSetApprovals } from "#package-approvals";

const CORE_REPO = "keychord/chords-chord";

/**
 * A package's own actions in its card header: open the repository it came from and update it
 * to the newest release, then a menu with the rest.
 */
export function PackageActions({
  name,
  repo,
  thirdParty,
}: {
  name: string;
  repo?: GitRepo;
  /** Set for an approved package from outside the official namespace, which can be revoked. */
  thirdParty?: ThirdPartyPackage;
}) {
  const openRepo = useMutation({ mutationFn: (url: string) => openUrl(url) });
  const update = useMutation({
    mutationFn: (slug: string) => taurpc.syncGitRepo(slug),
    onSuccess: (updated) =>
      toast.success(
        updated.headShortSha && updated.headShortSha !== repo?.headShortSha
          ? `Updated ${name} to ${updated.headShortSha}.`
          : `${name} is up to date.`,
      ),
  });
  const preRelease = useMutation({
    mutationFn: ({ slug, preRelease }: { slug: string; preRelease: boolean }) =>
      taurpc.setGitRepoPreRelease(slug, preRelease),
    onSuccess: (_, { preRelease }) =>
      toast.success(
        preRelease ? `${name} now gets pre-releases.` : `${name} now gets releases only.`,
      ),
  });
  const remove = useMutation({
    mutationFn: (slug: string) => taurpc.removeGitRepo(slug),
    onSuccess: () => toast.success(`Removed ${name}.`),
  });
  const revoke = useSetApprovals();
  const busy = update.isPending || preRelease.isPending || remove.isPending || revoke.isPending;
  const removable = repo && repo.slug.toLowerCase() !== CORE_REPO;
  const hasMenu = Boolean(repo || thirdParty);

  return (
    // A fixed width, so every card's count and chevron line up whatever actions it has.
    <div className="mac-package-actions">
      {repo && (
        // The shared Button drops `title`, so these are plain buttons.
        <button
          type="button"
          className="mac-button"
          data-icon
          data-borderless
          aria-label={`Open ${repo.slug} on GitHub`}
          title="Open Repository"
          onClick={() => openRepo.mutate(repo.url)}
        >
          <ExternalLink size={14} strokeWidth={1.8} aria-hidden="true" />
        </button>
      )}
      {repo && (
        <button
          type="button"
          className="mac-button"
          aria-label={`Update ${name}`}
          title={
            repo.preRelease
              ? "Install the newest pre-release now"
              : "Install the newest release now"
          }
          disabled={busy}
          onClick={() => update.mutate(repo.slug)}
        >
          {update.isPending ? "Updating…" : "Update"}
        </button>
      )}
      {hasMenu && (
        <DropdownMenu>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label={`More actions for ${name}`}
            isDisabled={busy}
          >
            <Ellipsis />
          </Button>
          <DropdownMenuContent align="end" className="w-48">
            {repo ? (
              <DropdownMenuItem
                onSelect={() =>
                  preRelease.mutate({ slug: repo.slug, preRelease: !repo.preRelease })
                }
              >
                <FlaskConical />
                {repo.preRelease ? "Use Releases" : "Use Pre-releases"}
              </DropdownMenuItem>
            ) : null}
            {thirdParty ? (
              <DropdownMenuItem
                onSelect={() => revoke.mutate({ targets: [thirdParty], approved: false })}
              >
                <ShieldOff />
                Revoke Approval
              </DropdownMenuItem>
            ) : null}
            {removable ? (
              <DropdownMenuItem variant="destructive" onSelect={() => remove.mutate(repo.slug)}>
                <Trash2 />
                Remove
              </DropdownMenuItem>
            ) : null}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
    </div>
  );
}
