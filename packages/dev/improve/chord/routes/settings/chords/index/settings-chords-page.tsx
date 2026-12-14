import {
  applyPackageOrder,
  canReorderPackages,
  ChordLibrary,
  listLibraryPackages,
  withPackageSources,
} from "#chord-library";
import { useMutation } from "@chord/com.npmjs.tanstack__react-query";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import { PendingApprovals } from "#package-approvals";
import {
  StateQueries,
  useChordPackageManagerState,
  useDesktopAppManagerState,
  useGitRepoStoreState,
  useSettingsState,
} from "@chord/dev.improve.chord.lib.state";
import { LocalFoldersCard } from "@chord/dev.improve.chord.routes.settings._components.local-folders-card";
import { PersonalChords } from "@chord/dev.improve.chord.routes.settings._components.personal-chords";
import { ChevronRight, FolderDown, ListOrdered, Search, X } from "lucide-react";
import {
  SegmentedControl,
  segmentPanelProps,
} from "@chord/dev.improve.chord.routes.settings._components.segmented-control";
import { useId, useMemo, useState } from "react";

export function SettingsChordsPage({ configurePackage }: { configurePackage?: string }) {
  return (
    <StateQueries
      queries={[useChordPackageManagerState(), useDesktopAppManagerState(), useGitRepoStoreState()]}
    >
      {(chordPackageManagerData, desktopAppManagerData, gitReposData) => (
        <SettingsChordsPageContent
          chordPackageManagerData={chordPackageManagerData}
          desktopAppManagerData={desktopAppManagerData}
          gitReposData={gitReposData}
          configurePackage={configurePackage}
        />
      )}
    </StateQueries>
  );
}

type View = "packages" | "personal";

export function SettingsChordsPageContent({
  chordPackageManagerData,
  desktopAppManagerData,
  gitReposData,
  configurePackage,
}: {
  chordPackageManagerData: NonNullable<ReturnType<typeof useChordPackageManagerState>["data"]>;
  desktopAppManagerData?: NonNullable<ReturnType<typeof useDesktopAppManagerState>["data"]>;
  gitReposData?: NonNullable<ReturnType<typeof useGitRepoStoreState>["data"]>;
  configurePackage?: string;
}) {
  const idPrefix = useId();
  const [view, setView] = useState<View>("packages");
  const [search, setSearch] = useState("");
  // Local Chords keeps its own query, so switching tabs doesn't carry a search across.
  const [localSearch, setLocalSearch] = useState("");
  const [editingOrder, setEditingOrder] = useState(false);
  const { packages, personalPackages, errors, packageRepos } = chordPackageManagerData;
  const thirdPartyPackages = useMemo(
    () => chordPackageManagerData.thirdPartyPackages ?? [],
    [chordPackageManagerData.thirdPartyPackages],
  );
  const apps = useMemo(
    () => desktopAppManagerData?.appsMetadata ?? {},
    [desktopAppManagerData?.appsMetadata],
  );
  const personalNames = useMemo(
    () => new Set(personalPackages.flatMap((state) => (state.name ? [state.name] : []))),
    [personalPackages],
  );
  const libraryPackages = useMemo(() => {
    return withPackageSources(
      listLibraryPackages(
        packages.filter((pkg) => !personalNames.has(pkg.name)),
        personalNames,
        apps,
      ),
      { repos: gitReposData?.repos, packageRepos, thirdParty: thirdPartyPackages, errors },
    );
  }, [
    packages,
    personalNames,
    apps,
    gitReposData?.repos,
    packageRepos,
    thirdPartyPackages,
    errors,
  ]);
  const {
    mutate: setPackageOrder,
    variables: savingOrder,
    isPending: savingPackageOrder,
    isError: packageOrderFailed,
  } = useMutation({
    mutationFn: (order: string[]) => taurpc.setPackageOrder(order),
    // Saves run one at a time, so the last order the user chose is the one Chord keeps.
    scope: { id: "package-order" },
  });
  // Show a dropped package in its new place while Chord saves the order and reranks.
  const shownPackages =
    savingPackageOrder && savingOrder
      ? applyPackageOrder(libraryPackages, savingOrder)
      : libraryPackages;
  // Third-party packages are listed with the others: one waiting for approval comes first, with
  // nothing loaded from it until it's approved.
  const pending = thirdPartyPackages.filter((pkg) => !pkg.approved);
  // An approved one that failed to load stays listed, with why, so it can still be revoked.
  const failed = thirdPartyPackages.filter(
    (pkg) =>
      pkg.approved &&
      !personalNames.has(pkg.name) &&
      !packages.some((loaded) => loaded.name === pkg.name),
  );

  const panel = (value: View) => segmentPanelProps(idPrefix, value, view);

  return (
    <div className="mac-page">
      <div className="mac-toolbar">
        <SegmentedControl
          label="Chords views"
          segments={[
            {
              value: "packages",
              label: "Packages",
              badge: { count: pending.length, label: `${pending.length} awaiting approval` },
            },
            { value: "personal", label: "Local Chords" },
          ]}
          value={view}
          onChange={setView}
          idPrefix={idPrefix}
        />
        {view === "packages" && canReorderPackages(shownPackages, search) && (
          <button
            type="button"
            className="mac-circle-button ml-auto"
            aria-pressed={editingOrder}
            aria-label={editingOrder ? "Done Editing Order" : "Edit Order"}
            title={
              editingOrder
                ? "Done"
                : "Edit Order: when two packages define the same chord, the higher one runs."
            }
            onClick={() => setEditingOrder(!editingOrder)}
          >
            <ListOrdered size={15} strokeWidth={2} aria-hidden="true" />
          </button>
        )}
        {
          <label className="mac-search">
            <Search size={13} aria-hidden="true" />
            <input
              aria-label={view === "packages" ? "Search packages" : "Search your chords files"}
              placeholder="Search"
              value={view === "packages" ? search : localSearch}
              onChange={(event) =>
                (view === "packages" ? setSearch : setLocalSearch)(event.target.value)
              }
            />
            {(view === "packages" ? search : localSearch) && (
              <button
                type="button"
                aria-label="Clear search"
                onClick={() => (view === "packages" ? setSearch : setLocalSearch)("")}
              >
                <X size={13} />
              </button>
            )}
          </label>
        }
      </div>

      <div {...panel("packages")}>
        <PendingApprovals packages={pending} />
        {/* Opening Chords to configure a package discloses that package in place. */}
        <ChordLibrary
          packages={shownPackages}
          unloaded={[...pending, ...failed]}
          errors={errors}
          apps={apps}
          search={search}
          initiallyExpanded={configurePackage}
          editing={editingOrder && canReorderPackages(shownPackages, search)}
          onReorder={setPackageOrder}
        />
        {packageOrderFailed && (
          <p role="alert" className="mac-section-footer text-destructive">
            Couldn't save the package order. Try moving the package again.
          </p>
        )}
        <DefaultGlobalPrefixSetting />
        <OtherSources />
      </div>
      <div {...panel("personal")}>
        <PersonalChords search={localSearch} />
      </div>
    </div>
  );
}

/**
 * Packages from places besides Chord's own catalog: a local folder, or a folder (or link) in
 * `~/.chord/packages`. Folded away, since most people never need it.
 */
function OtherSources() {
  return (
    <details className="mac-section other-sources">
      <summary className="mac-section-header other-sources-summary">
        <ChevronRight size={13} aria-hidden="true" className="other-sources-chevron" />
        <span className="mac-section-title">Other sources</span>
        <span className="mac-section-subtitle">Local folders and third-party packages</span>
      </summary>
      <div className="space-y-5 pt-2">
        <LocalFoldersCard />
        <div className="mac-list">
          <p className="mac-row mac-row-muted mac-install-row">
            <span className="mac-icon" aria-hidden="true">
              <FolderDown size={16} strokeWidth={1.6} />
            </span>
            <span className="min-w-0 flex-1">
              Install a third-party package: extract it into{" "}
              <code>~/.chord/packages/&lt;name&gt;</code>, or link a folder there, then restart
              Chord. A link to a folder of <code>chords-*</code> packages, such as a monorepo
              checkout, adds each of them. They appear with your packages, waiting for review.
            </span>
          </p>
        </div>
      </div>
    </details>
  );
}

/** Saves the prefix as soon as it changes, like a native preference: no Save button. */
function DefaultGlobalPrefixSetting() {
  const current = useSettingsState().data?.defaultGlobalPrefixForPlaceholders;
  const [draft, setDraft] = useState<string | null>(null);
  const inputId = useId();
  const save = useMutation({
    mutationFn: (symbol: string) => taurpc.setDefaultGlobalPrefixForPlaceholders(symbol),
    onSuccess: () => setDraft(null),
  });
  if (current === undefined) return null;

  return (
    <div className="mac-section">
      <div className="mac-list">
        <div className="mac-row">
          <label htmlFor={inputId} className="mac-row-text">
            <span className="mac-row-title">Default global prefix for placeholders</span>
            <span id={`${inputId}-help`} className="mac-row-subtitle">
              Added before each package&apos;s prefix letter. Expand a package to give it its own.
            </span>
          </label>
          <input
            id={inputId}
            aria-describedby={`${inputId}-help`}
            value={draft ?? current}
            onChange={(event) => {
              const next = event.target.value;
              save.reset();
              setDraft(next);
              if (next && next !== current) save.mutate(next);
            }}
            className="mac-field w-9 px-0 text-center font-mono"
            autoComplete="off"
            spellCheck={false}
            maxLength={1}
            disabled={save.isPending}
          />
        </div>
      </div>
      {save.isError ? (
        <p role="alert" className="mac-section-footer text-destructive">
          {typeof save.error === "object" && "Message" in save.error
            ? String(save.error.Message)
            : String(save.error)}
        </p>
      ) : null}
    </div>
  );
}
