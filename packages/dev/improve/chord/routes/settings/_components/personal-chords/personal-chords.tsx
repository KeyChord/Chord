import type {
  ChordsFileProblem,
  PersonalPackageFiles,
  PersonalPackages,
} from "@chord/dev.improve.chord.api.taurpc";
import type {
  ChordPackage,
  DesktopAppMetadata,
  PersonalPackageState,
} from "@chord/dev.improve.chord.lib.typeshare";
import { useMutation, useQuery, useQueryClient } from "@chord/com.npmjs.tanstack__react-query";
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
import type { CodeEditorDiagnostic } from "@chord/dev.improve.chord.components.ui.code-editor";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@chord/dev.improve.chord.components.ui.dialog";
import { KeyLabel } from "@chord/dev.improve.chord.components.ui.kbd";
import { GroupCard } from "@chord/dev.improve.chord.components.ui.group-card";
import { Select } from "@chord/dev.improve.chord.components.ui.select";
import {
  SettingsInspector,
  SettingsInspectorHeader,
} from "@chord/dev.improve.chord.routes.settings._components.inspector";
import {
  desktopPlatform,
  StateQueries,
  useChordPackageManagerState,
  useDesktopAppManagerState,
} from "@chord/dev.improve.chord.lib.state";
import { useDrafts } from "@chord/dev.improve.chord.lib.state/drafts";
import { errorMessage } from "@chord/dev.improve.chord.lib.state/query-client";
import { AppWindow, ChevronRight, FileText, Folder, Globe } from "lucide-react";
import { lazy, Suspense, useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import {
  ALL_APPS_PATHSLUG,
  chordsFileAppId,
  chordsFilePathslug,
  describeChordsFile,
  isValidAppId,
  isValidPackageDirname,
  newChordsFileContents,
} from "#personal-chords-file";

// CodeMirror loads when a file first opens, so it stays out of the chord panel's bundle.
const CodeEditor = lazy(() =>
  import("@chord/dev.improve.chord.components.ui.code-editor").then(({ CodeEditor }) => ({
    default: CodeEditor,
  })),
);

const PERSONAL_PACKAGES_KEY = ["personal-packages"];
const DEFAULT_PACKAGE = "default";

/** An unsaved edit. `base` is the file as it was when editing started; saving refuses to
 * overwrite changes made on disk since then. */
type Edit = { base: string; draft: string };
type EditUpdate = (current: Edit | null) => Edit | null;

function isEdit(value: unknown): value is Edit {
  return (
    !!value &&
    typeof value === "object" &&
    "base" in value &&
    typeof value.base === "string" &&
    "draft" in value &&
    typeof value.draft === "string"
  );
}

type FileRef = { dirname: string; pathslug: string };

function fileKey({ dirname, pathslug }: FileRef) {
  return ["personal-chords-file", dirname, pathslug];
}

function editKey({ dirname, pathslug }: FileRef) {
  return `${dirname}/${pathslug}`;
}

export function PersonalChords({ search = "" }: { search?: string }) {
  const personalPackagesQuery = useQuery({
    queryKey: PERSONAL_PACKAGES_KEY,
    queryFn: () => taurpc.listPersonalPackages(),
  });
  const apps = useDesktopAppManagerState().data?.appsMetadata;
  return (
    <StateQueries queries={[personalPackagesQuery, useChordPackageManagerState()]}>
      {(listing, { packages, errors, personalPackages }) => (
        <PersonalChordsContent
          listing={listing}
          states={personalPackages}
          errors={errors}
          packages={packages}
          appIds={appIdsWithChords(packages)}
          apps={apps}
          search={search}
        />
      )}
    </StateQueries>
  );
}

/** Apps that loaded packages have chords for, offered when adding a file for an app. */
function appIdsWithChords(packages: ChordPackage[]) {
  const appIds = new Set<string>();
  for (const chordPackage of packages) {
    for (const pathslug of Object.keys(chordPackage.compiledChordsFiles)) {
      const appId = chordsFileAppId(pathslug);
      if (appId) appIds.add(appId);
    }
  }
  return [...appIds].sort();
}

export function PersonalChordsContent({
  listing,
  states,
  errors,
  packages = [],
  appIds,
  apps = {},
  search = "",
}: {
  listing: PersonalPackages;
  /** The packages as the last reload saw them. */
  states: PersonalPackageState[];
  /** Load errors from the last reload, by package name. */
  errors: Record<string, string[]>;
  packages?: ChordPackage[];
  appIds: string[];
  apps?: Record<string, DesktopAppMetadata>;
  /** Filters files by app, file name, path or package folder. */
  search?: string;
}) {
  const [selected, setSelected] = useState<FileRef | null>(null);
  const [edits, updateEdit] = useDrafts("chords-files", isEdit);
  const [addingTo, setAddingTo] = useState<string | null>(null);
  const current = currentFile(listing.packages, selected);
  const existing = listing.packages.map((pkg) => pkg.dirname);
  // Hiding the editor keeps its draft; the file's row says it's unsaved.
  const closeEditor = useCallback(() => setSelected(null), []);

  function editor(file: FileRef) {
    const key = editKey(file);
    const { title, appId } = describeChordsFile(file.pathslug);
    const appName = appId ? apps[appId]?.displayName?.trim() : undefined;
    const path = `${file.dirname}/${file.pathslug}`;
    return (
      <SettingsInspector onClose={closeEditor}>
        <section aria-label={`Edit ${path}`} className="flex h-full min-h-0 flex-col">
          <SettingsInspectorHeader
            icon={<FileIcon pathslug={file.pathslug} apps={apps} />}
            title={appName || title}
            subtitle={<span className="font-mono">{path}</span>}
            closeLabel="Hide Editor"
            onClose={closeEditor}
          />
          <FileEditor
            key={key}
            file={file}
            edit={edits[key] ?? null}
            onEdit={(update) => updateEdit(key, update)}
          />
        </section>
      </SettingsInspector>
    );
  }

  return (
    <section aria-label="Local Chords">
      {listing.packages.length === 0 ? (
        <div className="mac-list">
          <p className="mac-row-empty">No packages yet. Create one to start writing chords.</p>
        </div>
      ) : (
        listing.packages.map((pkg) => {
          const state = states.find((candidate) => candidate.dirname === pkg.dirname);
          return (
            <PackageSection
              key={pkg.dirname}
              pkg={pkg}
              state={state}
              errors={state?.name ? (errors[state.name] ?? []) : []}
              loadedPackage={packages.find((loaded) => loaded.name === state?.name)}
              apps={apps}
              edits={edits}
              openFile={current?.dirname === pkg.dirname ? current.pathslug : undefined}
              search={search}
              onSelect={(file) =>
                // The open file's row hides the editor again.
                setSelected(current && editKey(current) === editKey(file) ? null : file)
              }
            />
          );
        })
      )}
      {current && editor(current)}
      <div className="mac-list-actions flex-wrap">
        <OpenInFinderButton label={`Open in ${FILE_MANAGER[desktopPlatform]}`} />
        <span className="flex-1" />
        <NewPackageButton existing={existing} />
        {listing.packages.length > 0 && (
          <AddFileButton
            packages={listing.packages}
            defaultDirname={addingTo ?? DEFAULT_PACKAGE}
            appIds={appIds}
            apps={apps}
            open={addingTo !== null}
            onOpenChange={(open) => setAddingTo(open ? (addingTo ?? DEFAULT_PACKAGE) : null)}
            onOpen={(file) => {
              setAddingTo(null);
              setSelected(file);
            }}
          />
        )}
      </div>
    </section>
  );
}

/** Only open an editor after Edit or Add File, and close it when its file is removed. */
function currentFile(packages: PersonalPackageFiles[], selected: FileRef | null): FileRef | null {
  if (
    selected &&
    packages.some(
      (pkg) => pkg.dirname === selected.dirname && pkg.files.includes(selected.pathslug),
    )
  ) {
    return selected;
  }
  return null;
}

/**
 * A local package's chords files, one row each like the Packages tab: the app, the file's
 * place in the package and its chord count. A row opens its file in the editor beside the page.
 */
function PackageSection({
  pkg,
  state,
  errors,
  loadedPackage,
  apps,
  edits,
  openFile,
  onSelect,
  search = "",
}: {
  pkg: PersonalPackageFiles;
  state: PersonalPackageState | undefined;
  errors: string[];
  loadedPackage: ChordPackage | undefined;
  apps: Record<string, DesktopAppMetadata>;
  edits: Record<string, Edit>;
  /** The pathslug of the file whose editor is open, if it's in this package. */
  openFile: string | undefined;
  onSelect: (file: FileRef) => void;
  search?: string;
}) {
  const problems = state?.error ? [state.error] : errors;
  const folder = pkg.path.replace(/^\/(?:Users|home)\/[^/]+/, "~");
  const loadsAs = state?.name && state.name !== pkg.dirname ? ` · loads as ${state.name}` : "";
  const query = search.trim().toLocaleLowerCase();
  const files = pkg.files.filter((pathslug) => {
    if (!query) return true;
    const { title, appId } = describeChordsFile(pathslug);
    const appName = appId ? apps[appId]?.displayName : undefined;
    return [pkg.dirname, pathslug, title, appName ?? ""].some((value) =>
      value.toLocaleLowerCase().includes(query),
    );
  });
  // A search hides folders with no matching files.
  if (query && files.length === 0) return null;
  // The folder is the section: one card with its files as rows, like a General page group.
  return (
    <div className="mac-section">
      {problems.length > 0 && <LoadErrors errors={problems} />}
      <GroupCard
        icon={<Folder size={17} strokeWidth={1.6} />}
        title={pkg.dirname}
        subtitle={
          <span className="font-mono" title={pkg.path}>
            {folder}
            {loadsAs && <span className="font-sans">{loadsAs}</span>}
          </span>
        }
        count={pkg.files.length}
        headerLabel={`${pkg.dirname} files`}
        listLabel={`Chords files in ${pkg.dirname}`}
        as="ul"
      >
        {files.length === 0 ? (
          <li className="mac-row mac-row-muted">No chords files yet.</li>
        ) : (
          files.map((pathslug) => {
            const file = { dirname: pkg.dirname, pathslug };
            const { title, appId } = describeChordsFile(pathslug);
            const appName = appId ? apps[appId]?.displayName?.trim() : undefined;
            // On Windows, Chord keys loaded files with backslashes.
            const chordCount = Object.values(loadedPackage?.compiledChordsFiles ?? {}).find(
              (loaded) => loaded.pathslug.replaceAll("\\", "/") === pathslug,
            )?.chords.length;
            const unsaved = editKey(file) in edits;
            const open = openFile === pathslug;
            return (
              <li key={pathslug}>
                <button
                  type="button"
                  className={open ? "mac-row bg-foreground/[0.06]" : "mac-row"}
                  aria-label={`Edit ${pathslug}`}
                  aria-current={open || undefined}
                  onClick={() => onSelect(file)}
                >
                  <span className="mac-icon" aria-hidden="true">
                    <FileIcon pathslug={pathslug} apps={apps} />
                  </span>
                  <span className="mac-row-text">
                    <span className="mac-row-title">{appName || title}</span>
                    <span className="mac-row-subtitle" title={`${pkg.path}/${pathslug}`}>
                      {unsaved && (
                        <span className="text-amber-700 dark:text-amber-300">Unsaved · </span>
                      )}
                      <span className="font-mono">{pathslug}</span>
                    </span>
                  </span>
                  {chordCount !== undefined && <span className="mac-row-detail">{chordCount}</span>}
                  <ChevronRight
                    className="mac-disclosure-chevron"
                    size={14}
                    strokeWidth={2.2}
                    aria-hidden="true"
                  />
                </button>
              </li>
            );
          })
        )}
      </GroupCard>
    </div>
  );
}

const FILE_MANAGER = { macos: "Finder", windows: "File Explorer", linux: "File Manager" };

function OpenInFinderButton({ dirname, label }: { dirname?: string; label: string }) {
  const open = useMutation({ mutationFn: () => taurpc.openPersonalPackage(dirname ?? null) });
  return (
    <button
      type="button"
      className="mac-button"
      onClick={() => open.mutate()}
      disabled={open.isPending}
    >
      {label}
    </button>
  );
}

function NewPackageButton({ existing }: { existing: string[] }) {
  const queryClient = useQueryClient();
  const [open, setOpen] = useState(false);
  const [dirname, setDirname] = useState(existing.includes(DEFAULT_PACKAGE) ? "" : DEFAULT_PACKAGE);
  const trimmed = dirname.trim();
  const invalid = trimmed !== "" && !isValidPackageDirname(trimmed);
  const taken = existing.includes(trimmed);
  const create = useMutation({
    mutationFn: () => taurpc.createPersonalPackage(trimmed),
    meta: { inlineError: true },
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: PERSONAL_PACKAGES_KEY });
      setOpen(false);
      setDirname("");
    },
  });
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        create.reset();
      }}
    >
      <Button type="button" variant="outline" size="sm" className="mac-button">
        New Package…
      </Button>

      <DialogContent>
        <form
          className="mac-page space-y-4"
          onSubmit={(event) => {
            event.preventDefault();
            if (trimmed && !invalid && !taken) create.mutate();
          }}
        >
          <DialogHeader>
            <DialogTitle>New Package</DialogTitle>
            <DialogDescription>
              Creates a folder in your packages folder with a starter chords file.
            </DialogDescription>
          </DialogHeader>
          <input
            className="mac-field w-full"
            aria-label="Package folder name"
            aria-invalid={invalid || taken || undefined}
            placeholder="work"
            value={dirname}
            onChange={(event) => setDirname(event.target.value)}
            spellCheck={false}
            autoCapitalize="none"
            autoCorrect="off"
            autoComplete="off"
            disabled={create.isPending}
          />
          {(invalid || taken) && (
            <p role="alert" className="text-xs text-destructive">
              {taken
                ? `${trimmed} already exists.`
                : "Start with a letter or digit, and use only letters, digits, hyphens, underscores, and periods."}
            </p>
          )}
          {create.isError && <ErrorMessage error={create.error} />}
          <DialogFooter>
            <button
              type="submit"
              className="mac-button"
              data-default
              disabled={!trimmed || invalid || taken || create.isPending}
            >
              {create.isPending ? "Creating…" : "Create Package"}
            </button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function LoadErrors({ errors }: { errors: string[] }) {
  return (
    <div
      role="alert"
      className="mb-2 space-y-2 rounded-[10px] border border-destructive/30 bg-destructive/5 p-3"
    >
      <p className="text-[13px] font-medium text-destructive">
        Some of these chords didn't load on the last reload.
      </p>
      {errors.map((error) => (
        <pre
          key={error}
          className="whitespace-pre-wrap break-words font-mono text-xs text-destructive"
        >
          {error}
        </pre>
      ))}
    </div>
  );
}

/** The icon for a chords file: the app's own icon when Chord knows it. */
function FileIcon({
  pathslug,
  apps,
}: {
  pathslug: string;
  apps: Record<string, DesktopAppMetadata>;
}) {
  const { appId } = describeChordsFile(pathslug);
  const icon = appId ? apps[appId]?.iconDataUrl : undefined;
  if (icon) return <img src={icon} alt="" />;
  const Icon = appId ? AppWindow : pathslug === ALL_APPS_PATHSLUG ? Globe : FileText;
  return <Icon size={17} strokeWidth={1.6} />;
}

/** A sheet that adds a chords file for every app or one app, then opens it. */
function AddFileButton({
  packages,
  defaultDirname,
  appIds,
  apps,
  open,
  onOpenChange,
  onOpen,
}: {
  packages: PersonalPackageFiles[];
  defaultDirname: string;
  appIds: string[];
  apps: Record<string, DesktopAppMetadata>;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onOpen: (file: FileRef) => void;
}) {
  const queryClient = useQueryClient();
  const [chosenDirname, setDirname] = useState<string | null>(null);
  const [appId, setAppId] = useState("");
  const [invalid, setInvalid] = useState(false);
  const dirname =
    packages.find((pkg) => pkg.dirname === (chosenDirname ?? defaultDirname))?.dirname ??
    packages[0]?.dirname ??
    DEFAULT_PACKAGE;
  const files = packages.find((pkg) => pkg.dirname === dirname)?.files ?? [];
  const create = useMutation({
    mutationFn: (file: FileRef) =>
      taurpc.savePersonalChordsFile(
        file.dirname,
        file.pathslug,
        newChordsFileContents(appId),
        null,
      ),
    meta: { inlineError: true },
    onSuccess: async (_, file) => {
      // Select the file once the list includes it, so the editor doesn't flash another file.
      await queryClient.invalidateQueries({ queryKey: PERSONAL_PACKAGES_KEY });
      setAppId("");
      onOpen(file);
    },
  });
  const suggestions = appIds.filter((id) => !files.includes(chordsFilePathslug(id)));
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        onOpenChange(next);
        setDirname(null);
        create.reset();
      }}
    >
      <Button type="button" variant="outline" size="sm" className="mac-button">
        Add File…
      </Button>
      <DialogContent>
        <form
          className="mac-page space-y-4"
          onSubmit={(event) => {
            event.preventDefault();
            if (appId.trim() !== "" && !isValidAppId(appId)) {
              setInvalid(true);
              return;
            }
            const file = { dirname, pathslug: chordsFilePathslug(appId) };
            if (files.includes(file.pathslug)) {
              setAppId("");
              onOpen(file);
            } else {
              create.mutate(file);
            }
          }}
        >
          <DialogHeader>
            <DialogTitle>Add Chords File</DialogTitle>
            <DialogDescription>
              Leave the app empty for chords that work in every app.
            </DialogDescription>
          </DialogHeader>
          <div className="grid grid-cols-[auto_1fr] items-center gap-x-3 gap-y-3">
            {packages.length > 1 && (
              <>
                <label className="text-right text-[13px]" htmlFor="personal-chords-package">
                  Package:
                </label>
                <Select
                  id="personal-chords-package"
                  aria-label="Package for the new chords file"
                  value={dirname}
                  onValueChange={setDirname}
                  disabled={create.isPending}
                  options={packages.map((pkg) => ({ value: pkg.dirname, label: pkg.dirname }))}
                  className="justify-self-start"
                />
              </>
            )}
            <label className="text-right text-[13px]" htmlFor="personal-chords-app-id">
              App:
            </label>
            <input
              id="personal-chords-app-id"
              className="mac-field w-full"
              aria-label="App bundle ID for a new chords file"
              aria-invalid={invalid || undefined}
              placeholder="com.apple.finder"
              list="personal-chords-app-ids"
              value={appId}
              onChange={(event) => {
                setAppId(event.target.value);
                setInvalid(false);
              }}
              spellCheck={false}
              autoCapitalize="none"
              autoCorrect="off"
              autoComplete="off"
              disabled={create.isPending}
            />
          </div>
          <datalist id="personal-chords-app-ids">
            {suggestions.map((id) => (
              <option key={id} value={id}>
                {apps[id]?.displayName?.trim()}
              </option>
            ))}
          </datalist>
          {invalid && (
            <p role="alert" className="text-xs text-destructive">
              Use a bundle ID made of letters, digits, hyphens, and periods, such as
              com.apple.finder.
            </p>
          )}
          {create.isError && <ErrorMessage error={create.error} />}
          <DialogFooter>
            <button type="submit" className="mac-button" data-default disabled={create.isPending}>
              {create.isPending ? "Adding…" : "Add File"}
            </button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/**
 * Checks the editor's contents with the same rules Chord loads files with, on every change.
 * Only the reply for the latest contents is kept, so replies arriving out of order can't show
 * a stale problem.
 */
function useChordsFileProblem(contents: string) {
  const [checked, setChecked] = useState<{
    contents: string;
    problem: ChordsFileProblem | null;
  } | null>(null);
  const latest = useRef(contents);
  useEffect(() => {
    latest.current = contents;
    taurpc.checkChordsFile(contents).then(
      (problem) => {
        if (latest.current === contents) setChecked({ contents, problem });
      },
      // Saving reports the same problems, so a failed check only loses the early warning.
      () => {},
    );
  }, [contents]);
  return checked;
}

/** A chords file's editor, filling the panel beside the page. Its actions sit in the footer. */
function FileEditor({
  file,
  edit,
  onEdit,
}: {
  file: FileRef;
  edit: Edit | null;
  onEdit: (update: EditUpdate) => void;
}) {
  const queryClient = useQueryClient();
  const formRef = useRef<HTMLFormElement>(null);
  const formId = useId();
  const fileQuery = useQuery({
    queryKey: fileKey(file),
    queryFn: () => taurpc.readPersonalChordsFile(file.dirname, file.pathslug),
  });
  const save = useMutation({
    mutationFn: (next: Edit) =>
      taurpc.savePersonalChordsFile(file.dirname, file.pathslug, next.draft, next.base),
    meta: { inlineError: true },
    onSuccess: (_, saved) => {
      queryClient.setQueryData(fileKey(file), saved.draft);
      // Typing may have continued while the save was in flight.
      onEdit((current) =>
        !current || current.draft === saved.draft ? null : { ...current, base: saved.draft },
      );
    },
  });
  const remove = useMutation({
    mutationFn: () => taurpc.deletePersonalChordsFile(file.dirname, file.pathslug),
    meta: { inlineError: true },
    onSuccess: async () => {
      onEdit(() => null);
      // The editor closes once the list drops the file; only then forget its contents.
      await queryClient.invalidateQueries({ queryKey: PERSONAL_PACKAGES_KEY });
      queryClient.removeQueries({ queryKey: fileKey(file) });
    },
  });
  const value = edit?.draft ?? fileQuery.data ?? "";
  const checked = useChordsFileProblem(value);
  const diagnostics = useMemo<CodeEditorDiagnostic[]>(() => {
    const problem = checked?.problem;
    return problem && problem.from !== null
      ? [{ from: problem.from, to: problem.to ?? problem.from, message: problem.message }]
      : [];
  }, [checked]);
  const path = `${file.dirname}/${file.pathslug}`;
  const contents = fileQuery.data;
  const dirty = edit !== null && contents !== undefined && edit.draft !== edit.base;
  const changedOnDisk = edit !== null && contents !== undefined && contents !== edit.base;
  const pending = save.isPending || remove.isPending;

  const actions = contents !== undefined && (
    <div className="mac-editor-actions">
      <DeleteFileButton path={path} disabled={pending} onDelete={() => remove.mutate()} />
      {dirty && (
        <button
          type="button"
          className="mac-button"
          onClick={() => {
            onEdit(() => null);
            save.reset();
            void fileQuery.refetch();
          }}
          disabled={pending}
        >
          Revert
        </button>
      )}
      <button
        type="submit"
        form={formId}
        className="mac-button"
        data-default
        disabled={!dirty || pending}
      >
        {save.isPending ? "Saving…" : "Save"}
      </button>
    </div>
  );

  if (contents === undefined) {
    return (
      <div className="min-h-0 flex-1 px-4 pb-3">
        <div>
          {fileQuery.isError ? (
            <div role="alert" className="space-y-2">
              <ErrorMessage error={fileQuery.error} />
              <button type="button" className="mac-button" onClick={() => void fileQuery.refetch()}>
                Retry
              </button>
            </div>
          ) : (
            <p role="status" className="mac-row-subtitle">
              Loading {path}…
            </p>
          )}
        </div>
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col px-4 pb-3">
      <form
        id={formId}
        ref={formRef}
        aria-label={`Edit ${path}`}
        className="flex min-h-0 flex-1 flex-col"
        onSubmit={(event) => {
          event.preventDefault();
          if (edit && dirty && !pending) save.mutate(edit);
        }}
      >
        {changedOnDisk && (
          <p role="alert" className="mac-editor-alert">
            This file changed on disk after you started editing, so saving won't overwrite it.
            Revert to load the new version.
          </p>
        )}
        <div className="min-h-0 flex-1 overflow-hidden rounded-[8px] bg-[var(--settings-group)] shadow-[0_0_0_0.5px_var(--settings-separator)] focus-within:shadow-[0_0_0_3px_color-mix(in_srgb,var(--focus)_40%,transparent)]">
          <Suspense fallback={<div role="status" aria-label="Loading editor" className="h-full" />}>
            <CodeEditor
              aria-label={`Contents of ${path}`}
              language="toml"
              value={value}
              onChange={(draft) => {
                onEdit((current) => {
                  const base = current?.base ?? contents;
                  return draft === base ? null : { base, draft };
                });
              }}
              onSave={() => formRef.current?.requestSubmit()}
              diagnostics={diagnostics}
              readOnly={remove.isPending}
              className="h-full"
            />
          </Suspense>
        </div>
        <div aria-live="polite" className="mac-editor-status flex-wrap">
          {checked?.problem ? (
            <span className="text-destructive">
              {checked.problem.from !== null && (
                <>Line {lineOf(checked.contents, checked.problem.from)}: </>
              )}
              {checked.problem.message}
            </span>
          ) : (
            <span>
              <kbd>
                {desktopPlatform === "macos" ? <KeyLabel label="⌘" /> : "Ctrl+"}S
              </kbd>{" "}
              saves and reloads Chord.{" "}
              <kbd>
                {desktopPlatform === "macos" ? <KeyLabel label="⌘" /> : "Ctrl+"}F
              </kbd>{" "}
              finds and replaces.
            </span>
          )}
          {actions}
        </div>
        {save.isError && <ErrorMessage error={save.error} />}
        {remove.isError && <ErrorMessage error={remove.error} />}
      </form>
    </div>
  );
}

function lineOf(contents: string, offset: number) {
  return contents.slice(0, offset).split("\n").length;
}

function DeleteFileButton({
  path,
  disabled,
  onDelete,
}: {
  path: string;
  disabled: boolean;
  onDelete: () => void;
}) {
  return (
    <AlertDialog>
      <Button
        type="button"
        variant="outline"
        aria-label={`Delete ${path}`}
        disabled={disabled}
        className="mac-button"
      >
        Delete…
      </Button>

      <AlertDialogContent size="sm">
        <AlertDialogHeader>
          <AlertDialogTitle>Delete this file?</AlertDialogTitle>
          <AlertDialogDescription>
            <code>{path}</code> and its chords are removed, and Chord reloads without them.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction variant="destructive" onClick={onDelete}>
            Delete
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function ErrorMessage({ error }: { error: unknown }) {
  return (
    <pre
      role="alert"
      className="whitespace-pre-wrap break-words font-mono text-xs text-destructive"
    >
      {errorMessage(error)}
    </pre>
  );
}
