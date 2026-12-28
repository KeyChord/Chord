import {
  applyPackageOrder,
  ChordLibrary,
  listLibraryPackages,
  withPackageSources,
} from "#chord-library";
import { useMutation } from "@chord/com.npmjs.tanstack__react-query";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import { AppsNeedingRelaunch } from "#apps-needing-relaunch";
import { PendingApprovals } from "#package-approvals";
import {
  StateQueries,
  useChordPackageManagerState,
  useDesktopAppManagerState,
  useGitRepoStoreState,
  useSettingsState,
} from "@chord/dev.improve.chord.lib.state";
import { LocalFoldersCard } from "@chord/dev.improve.chord.routes.settings._components.local-folders-card";
import {
  listPlaceholders,
  PackagePlaceholders,
} from "@chord/dev.improve.chord.routes.settings._components.package-placeholders";
import { PersonalChords } from "@chord/dev.improve.chord.routes.settings._components.personal-chords";
import { ChevronRight, FolderDown, Search, X } from "lucide-react";
import {
  SegmentedControl,
  segmentPanelProps,
} from "@chord/dev.improve.chord.routes.settings._components.segmented-control";
import { useId, useMemo, useState } from "react";
import { errorMessage } from "@chord/dev.improve.chord.lib.state/query-client";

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
    meta: { inlineError: true },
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
        {
          <label className="mac-search">
            <Search size={13} aria-hidden="true" />
            <input
              aria-label={
                view === "packages" ? "Search packages and chords" : "Search your chords files"
              }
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

      <AppsNeedingRelaunch
        bundleIds={desktopAppManagerData?.appsNeedingRelaunch ?? []}
        apps={apps}
      />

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
        {!localSearch.trim() &&
          personalPackages.map(({ dirname, name }) => (
            <PackagePlaceholders
              key={dirname}
              title={`Placeholders in ${dirname}`}
              entries={listPlaceholders(packages.filter((pkg) => pkg.name === name))}
              apps={apps}
            />
          ))}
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
    meta: { inlineError: true },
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
            onFocus={(event) => event.currentTarget.select()}
            onBlur={() => {
              if (!draft) setDraft(null);
            }}
            // Read-only rather than disabled, which would drop the focus after every change.
            readOnly={save.isPending}
          />
        </div>
      </div>
      {save.isError ? (
        <p role="alert" className="mac-section-footer text-destructive">
          {errorMessage(save.error)}
        </p>
      ) : null}
    </div>
  );
}
