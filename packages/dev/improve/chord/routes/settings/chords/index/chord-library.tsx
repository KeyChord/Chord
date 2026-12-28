import type {
  Chord,
  ChordPackage,
  DesktopAppMetadata,
  GitRepo,
  ThirdPartyPackage,
} from "@chord/dev.improve.chord.lib.typeshare";
import { useActivationKeys } from "@chord/dev.improve.chord.lib.state";
import {
  chordsFileAppId,
  isBundledChordsFile,
} from "@chord/dev.improve.chord.lib.state/chords-file";
import {
  activationKeysLabel,
  DEFAULT_ACTIVATION_KEYS,
  type ActivationKeys,
} from "@chord/dev.improve.chord.lib.state/activation-keys";
import { GroupCard } from "@chord/dev.improve.chord.components.ui.group-card";
import { ActivationKeyLabel } from "@chord/dev.improve.chord.components.ui.kbd";
import {
  listPlaceholders,
  PackagePlaceholders,
  placeholderNeedsKeys,
  type PlaceholderEntry,
} from "@chord/dev.improve.chord.routes.settings._components.package-placeholders";
import { GripVertical, Keyboard, Package, ShieldAlert } from "lucide-react";
import { ApproveDialog, displayPackagePath } from "#package-approvals";
import { PackageActions } from "#package-actions";
import {
  memo,
  startTransition,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
} from "react";
import { flushSync } from "react-dom";

export interface LibraryChord {
  id: string;
  chord: Chord;
  pathslug: string;
  appId?: string;
  appLabel: string;
}

const EVERY_APP = "Every app";

/** Keep registry priority and distinguish identical triggers in different files and packages. */
export function listLibraryChords(
  packages: ChordPackage[],
  apps: Record<string, DesktopAppMetadata>,
): LibraryChord[] {
  return packages.flatMap((pkg) => {
    const globalIds = new Set(
      pkg.globalChords.map((ref) => chordId(pkg.name, ref.chordsFilePathslug, ref.chord)),
    );
    const files = Object.values(pkg.compiledChordsFiles).filter(
      (file) => !isBundledChordsFile(file.pathslug),
    );
    return files.flatMap((file) => {
      const fileAppId = chordsFileAppId(file.pathslug);
      return file.chords.map((chord) => {
        const id = chordId(pkg.name, file.pathslug, chord);
        const appId = globalIds.has(id) ? undefined : fileAppId;
        return {
          id,
          chord,
          pathslug: file.pathslug,
          appId,
          appLabel: appId
            ? apps[appId]?.displayName?.trim() || file.name.trim() || appId
            : EVERY_APP,
        };
      });
    });
  });
}

function chordId(packageName: string, pathslug: string, chord: Chord) {
  return JSON.stringify([packageName, pathslug, chord.index, chord.rawTrigger]);
}

const CORE_PACKAGE = "@keychord/chords-chord";

export interface LibraryPackage {
  name: string;
  /** The manifest's `displayName`, shown in place of the package name. */
  displayName?: string;
  chords: LibraryChord[];
  placeholders: PlaceholderEntry[];
  appLabels: string[];
  appId?: string;
  /** The GitHub repository the package was installed from. */
  repo?: GitRepo;
  /** Set for a package from outside the official namespace, which the user approved. */
  thirdParty?: ThirdPartyPackage;
  /** Problems from the last reload: files that didn't load. */
  errors?: string[];
  /** The chords a search found, when it's they that match and not the package itself. */
  matches?: LibraryChord[];
}

/** Where each package came from and what went wrong loading it, for the cards' actions. */
export function withPackageSources(
  packages: LibraryPackage[],
  {
    repos = {},
    packageRepos = {},
    thirdParty = [],
    errors = {},
  }: {
    repos?: Record<string, GitRepo>;
    packageRepos?: Record<string, string>;
    thirdParty?: ThirdPartyPackage[];
    errors?: Record<string, string[]>;
  },
): LibraryPackage[] {
  return packages.map((entry) => {
    const slug = packageRepos[entry.name];
    return {
      ...entry,
      repo: slug ? repos[slug] : undefined,
      thirdParty: thirdParty.find((pkg) => pkg.name === entry.name && pkg.approved),
      errors: errors[entry.name],
    };
  });
}

/** Keep the registry's package order. */
export function listLibraryPackages(
  packages: ChordPackage[],
  apps: Record<string, DesktopAppMetadata>,
): LibraryPackage[] {
  return packages.map((pkg) => {
    const chords = listLibraryChords([pkg], apps);
    const appIds = new Set(chords.map((row) => row.appId));
    return {
      name: pkg.name,
      displayName: pkg.displayName,
      chords,
      placeholders: listPlaceholders([pkg]),
      appLabels: [...new Set(chords.map((row) => row.appLabel))],
      appId: appIds.size === 1 ? chords[0]?.appId : undefined,
    };
  });
}

export function canReorderPackages(packages: LibraryPackage[], search = ""): boolean {
  return !search.trim() && packages.length > 1;
}

export type DropPlace = "before" | "after";

export function movePackage(
  packages: LibraryPackage[],
  name: string,
  target: string,
  place: DropPlace,
): string[] | undefined {
  const order = packages.map((pkg) => pkg.name);
  const sourceIndex = order.indexOf(name);
  const targetIndex = order.indexOf(target);
  if (sourceIndex === -1 || targetIndex === -1 || sourceIndex === targetIndex) return undefined;
  const insertAt = targetIndex + (place === "after" ? 1 : 0) - Number(sourceIndex < targetIndex);
  if (sourceIndex === insertAt) return undefined;
  order.splice(sourceIndex, 1);
  order.splice(insertAt, 0, name);
  return order;
}

/** Preview the saved order while retaining the positions of packages it doesn't name. */
export function applyPackageOrder(packages: LibraryPackage[], order: string[]): LibraryPackage[] {
  const position = new Map(order.map((name, index) => [name, index]));
  const listed = (pkg: LibraryPackage) => position.has(pkg.name);
  const sorted = packages
    .filter(listed)
    .toSorted((a, b) => position.get(a.name)! - position.get(b.name)!)
    .values();
  return packages.map((pkg) => (listed(pkg) ? sorted.next().value! : pkg));
}

interface Drop {
  target: string;
  place: DropPlace;
  /** The order to save if the package is dropped here. */
  order: string[];
}

interface DragState {
  name: string;
  pointerId: number;
  /** The pointer's latest viewport y. */
  y: number;
  /** How far below the card's top edge the pointer grabbed it, so the card follows the pointer. */
  grab: number;
  scroller: HTMLElement;
  drop?: Drop;
  /** The pending auto-scroll frame, while the pointer rests near the scroller's edge. */
  frame?: number;
}

/** The nearest ancestor that scrolls vertically, where dragging near an edge scrolls. */
function scrollParent(node: HTMLElement): HTMLElement {
  for (let parent = node.parentElement; parent; parent = parent.parentElement) {
    const { overflowY } = getComputedStyle(parent);
    if (
      (overflowY === "auto" || overflowY === "scroll") &&
      parent.scrollHeight > parent.clientHeight
    ) {
      return parent;
    }
  }
  return (document.scrollingElement as HTMLElement | null) ?? document.documentElement;
}

const autoScrollEdge = 48;

/** Pixels to scroll this frame: faster the closer the pointer is to (or past) an edge. */
function autoScrollStep({ scroller, y }: DragState): number {
  const { top, bottom } =
    scroller === document.scrollingElement
      ? { top: 0, bottom: window.innerHeight }
      : scroller.getBoundingClientRect();
  const past =
    y < top + autoScrollEdge
      ? y - (top + autoScrollEdge)
      : y > bottom - autoScrollEdge
        ? y - (bottom - autoScrollEdge)
        : 0;
  return Math.max(-24, Math.min(24, Math.round(past / 3)));
}

const actionKinds = {
  shortcut: { label: "Shortcut" },
  shell: { label: "Shell command" },
  emit: { label: "Script" },
  builtin: { label: "Chord action" },
} as const;

/** Splits `AccessibilityInspector` into `Accessibility Inspector`. */
function spaceWords(text: string) {
  return text.replace(/([a-z])([A-Z])/g, "$1 $2");
}

/**
 * A readable title for a package: the `displayName` its manifest declares, else the app's own
 * name for an app package, otherwise the part
 * after `chords-`, so `@keychord/chords-spotify` reads as "Spotify".
 */
export function packageTitle(entry: LibraryPackage, app?: DesktopAppMetadata): string {
  const declared = entry.displayName?.trim();
  if (declared) return declared;
  const appName = app?.displayName?.trim();
  if (appName) return appName;
  const base = entry.name.replace(/^@[^/]+\//, "").replace(/^chords-/, "");
  // Reverse-DNS names (com.apple.Safari) read best as their last part.
  const last = /^[a-z]+\.[a-z0-9-]+\./i.test(base) ? base.split(".").at(-1)! : base;
  const words = spaceWords(last).replace(/[-_]+/g, " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

function plural(count: number, noun: string) {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

/** A package's icon for its card header: the app's own icon, else a glyph for its kind. */
function PackageIcon({ entry, app }: { entry: LibraryPackage; app?: DesktopAppMetadata }) {
  if (app?.iconDataUrl) return <img src={app.iconDataUrl} alt="" />;
  const Icon = entry.name === CORE_PACKAGE ? Keyboard : Package;
  return <Icon size={17} strokeWidth={1.6} />;
}

/** The keys each placeholder stands for in one chords file: the user's keys, else the default. */
export type PlaceholderKeys = (pathslug: string, name: string) => string | undefined;

export function placeholderKeys(entries: PlaceholderEntry[]): PlaceholderKeys {
  return (pathslug, name) => {
    const match =
      entries.find((e) => e.pathslug === pathslug && e.placeholder.name === name) ??
      entries.find((e) => e.placeholder.name === name);
    return match ? (match.placeholder.assigned ?? match.placeholder.default) : undefined;
  };
}

/**
 * A chord sequence on one keycap. Placeholders such as `<>` show the
 * keys they stand for, so the cap reads as what you press; one without keys stays dimmed.
 */
export function ChordKeys({
  sequence,
  resolve,
  activationKeys = DEFAULT_ACTIVATION_KEYS,
}: {
  sequence: string;
  activationKeys?: ActivationKeys;
  resolve?: (name: string) => string | undefined;
}) {
  const tokens = (sequence.match(/<[^<>]*>|[\s\S]/gu) ?? []).map((token) => {
    if (token.length === 1) return { text: token === " " ? "␣" : token };
    const keys = resolve?.(token);
    return keys ? { text: keys, prefix: true } : { text: token, unresolved: true };
  });
  const pressed = tokens.map((token) => token.text).join("");
  const activation = activationKeysLabel(activationKeys);
  const shortcut = `${activation}, then ${pressed}`;
  return (
    <kbd className="mac-keycap" title={shortcut} aria-label={shortcut}>
      <span className="mr-1" aria-hidden="true">
        <ActivationKeyLabel label={activation} />
      </span>
      {tokens.map((token, index) => (
        <span
          key={index}
          data-prefix={token.prefix || undefined}
          data-placeholder={token.unresolved || undefined}
          aria-hidden="true"
        >
          {token.text}
        </span>
      ))}
    </kbd>
  );
}

function ChordLabel({ entry }: { entry: LibraryChord }) {
  const kind = entry.chord.actions[0] ? actionKinds[entry.chord.actions[0].type] : undefined;
  return (
    <span className="mac-row-text">
      <span className="mac-row-title" title={entry.chord.name}>
        {entry.chord.name}
      </span>
      <span className="mac-row-subtitle">{kind?.label ?? "No actions"}</span>
    </span>
  );
}

/** A card with more chords than this draws them in steps; any other draws them all at once. */
const LARGE_CARD_CHORDS = 200;
const CHORDS_PER_STEP = 40;
/** Each step lays the whole card out again, so thousands of chords take longer steps, not more. */
const MAX_STEPS = 25;
/** What a large card draws as it opens: more rows than a window shows. */
const FIRST_CHORDS = 80;
/** Every row is this tall: its text never wraps, and its line heights are fixed. */
const CHORD_ROW_HEIGHT = 46;

/**
 * Some of a table's rows. Until `drawn`, one empty row holds their place, unless they come near
 * the visible part of the page first.
 */
const ChordRows = memo(function ChordRows({
  chords,
  resolve,
  activationKeys,
  drawn,
}: {
  chords: LibraryChord[];
  resolve: PlaceholderKeys;
  activationKeys: ActivationKeys;
  drawn: boolean;
}) {
  const placeRef = useRef<HTMLTableRowElement>(null);
  const [near, setNear] = useState(false);
  const shows = drawn || near;
  useEffect(() => {
    const place = placeRef.current;
    if (shows || !place) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) setNear(true);
      },
      { root: scrollParent(place), rootMargin: "100% 0px" },
    );
    observer.observe(place);
    return () => observer.disconnect();
  }, [shows]);
  if (!shows) {
    return (
      <tr ref={placeRef} aria-hidden="true" style={{ height: chords.length * CHORD_ROW_HEIGHT }}>
        <td colSpan={2} />
      </tr>
    );
  }
  return chords.map((entry) => (
    <tr key={entry.id} data-chord className="h-[46px]">
      <td className="w-full max-w-0 py-1.5 pl-3.5">
        <ChordLabel entry={entry} />
      </td>
      <td className="whitespace-nowrap py-1.5 pl-3 pr-3.5 text-right">
        <ChordKeys
          activationKeys={activationKeys}
          sequence={entry.chord.rawTrigger}
          resolve={(name) => resolve(entry.pathslug, name)}
        />
      </td>
    </tr>
  ));
});

function ChordTable({
  chords,
  resolve,
  drawn,
}: {
  chords: LibraryChord[];
  resolve: PlaceholderKeys;
  /** How many of the chords to draw now; the rest follow. */
  drawn: number;
}) {
  const activationKeys = useActivationKeys();
  const steps = useMemo(
    () =>
      Array.from({ length: Math.ceil(chords.length / CHORDS_PER_STEP) }, (_, step) =>
        chords.slice(step * CHORDS_PER_STEP, (step + 1) * CHORDS_PER_STEP),
      ),
    [chords],
  );
  return (
    <table className="w-full" aria-label={`${chords[0]!.appLabel} chords`}>
      <thead className="sr-only">
        <tr>
          <th scope="col">Chord</th>
          <th scope="col">Keys</th>
        </tr>
      </thead>
      <tbody>
        {steps.map((rows, step) => (
          <ChordRows
            key={step}
            chords={rows}
            resolve={resolve}
            activationKeys={activationKeys}
            drawn={step * CHORDS_PER_STEP < drawn}
          />
        ))}
      </tbody>
    </table>
  );
}

function LoadErrors({ errors }: { errors: string[] }) {
  return errors.map((message) => (
    <p
      key={message}
      role="alert"
      className="mac-row mac-row-subtitle wrap-anywhere whitespace-pre-wrap text-destructive"
    >
      {message}
    </p>
  ));
}

/**
 * What a package shows when its row is disclosed: its placeholders, then its chords under a
 * small heading per app.
 */
export function PackageContents({
  entry,
  apps,
}: {
  entry: LibraryPackage;
  apps: Record<string, DesktopAppMetadata>;
}) {
  const shown = entry.matches ?? entry.chords;
  const showsPlaceholders = entry.placeholders.length > 0 && !entry.matches;
  const groups = useMemo(() => {
    const byApp = new Map<string | undefined, LibraryChord[]>();
    for (const row of shown) {
      const group = byApp.get(row.appId);
      if (group) group.push(row);
      else byApp.set(row.appId, [row]);
    }
    let before = 0;
    return [...byApp].map(([appId, chords]) => {
      const group = { appId, chords, before };
      before += chords.length;
      return group;
    });
  }, [shown]);
  // Drawing thousands of rows at once would hold up the window. Each step waits for the one
  // before it, and gives way to clicks, typing and scrolling.
  const [drawn, setDrawn] = useState(
    shown.length > LARGE_CARD_CHORDS ? FIRST_CHORDS : Number.POSITIVE_INFINITY,
  );
  useEffect(() => {
    if (drawn >= shown.length) return;
    const step = Math.max(CHORDS_PER_STEP, Math.ceil(shown.length / MAX_STEPS));
    startTransition(() => setDrawn(drawn + step));
  }, [drawn, shown.length]);
  const resolve = useMemo(() => placeholderKeys(entry.placeholders), [entry.placeholders]);
  return (
    <>
      {entry.errors && <LoadErrors errors={entry.errors} />}
      {/* Inside the package's card, small headings mark each part. */}
      {showsPlaceholders && (
        <>
          <div className="mac-row mac-subheader">Placeholders</div>
          <PackagePlaceholders entries={entry.placeholders} apps={apps} inline />
        </>
      )}
      {groups.map(({ appId, chords, before }) => (
        <div key={appId ?? "global"}>
          {(groups.length > 1 || showsPlaceholders) && (
            <div className="mac-row mac-subheader" title={appId}>
              {chords[0]!.appLabel}
            </div>
          )}
          <ChordTable chords={chords} resolve={resolve} drawn={drawn - before} />
        </div>
      ))}
      {entry.chords.length === 0 && (
        <p className="mac-row mac-row-muted">No chords loaded in this package.</p>
      )}
    </>
  );
}

function matchesSearch(labels: string[], search: string) {
  const query = search.trim().toLocaleLowerCase();
  return !query || labels.some((label) => label.toLocaleLowerCase().includes(query));
}

/** Opening every card a short search such as "e" matches would list thousands of chords. */
const MAX_DISCLOSED_MATCHES = 100;

/**
 * The packages a search finds: whole ones by package or app name, others with just the chords
 * whose name contains it or whose keys start with it. Keys keep their case, as `M` is Shift-M.
 */
export function searchPackages(packages: LibraryPackage[], search: string): LibraryPackage[] {
  const keys = search.trim();
  if (!keys) return packages;
  return packages.flatMap((entry) => {
    const apps = entry.appLabels.filter((label) => label !== EVERY_APP);
    if (matchesSearch([entry.name, entry.displayName ?? "", ...apps], search)) return [entry];
    const resolve = placeholderKeys(entry.placeholders);
    const matches = entry.chords.filter(
      ({ chord, pathslug }) =>
        matchesSearch([chord.name], search) ||
        chord.rawTrigger
          .replace(/<[^<>]*>/g, (token) => resolve(pathslug, token) ?? token)
          .startsWith(keys),
    );
    return matches.length > 0 ? [{ ...entry, matches }] : [];
  });
}

/**
 * A third-party package with nothing loaded: one waiting for approval, tinted as a warning, or
 * an approved one that failed to load, with its errors.
 */
function UnloadedPackageCard({ pkg, errors = [] }: { pkg: ThirdPartyPackage; errors?: string[] }) {
  const path = <span title={pkg.path}>{displayPackagePath(pkg.path)}</span>;
  if (!pkg.approved) {
    return (
      <GroupCard
        className="mac-group-warning"
        rootProps={{ "data-pending": pkg.identity }}
        icon={<ShieldAlert size={17} strokeWidth={1.7} />}
        title={pkg.name}
        subtitle={
          <>
            <span className="text-amber-700 dark:text-amber-300">Awaiting approval</span>
            {" · "}
            {path}
          </>
        }
        actions={
          <ApproveDialog
            packages={[pkg]}
            label="Review…"
            ariaLabel={`Review ${pkg.name} for approval`}
          />
        }
      />
    );
  }
  return (
    <GroupCard
      icon={<Package size={17} strokeWidth={1.6} />}
      title={pkg.name}
      subtitle={
        <>
          <span className="text-destructive">Approved · didn&apos;t load</span>
          {" · "}
          {path}
        </>
      }
      headerLabel={`Show why ${pkg.name} didn't load`}
      actions={<PackageActions name={pkg.name} thirdParty={pkg} />}
    >
      {errors.length > 0 ? (
        <LoadErrors errors={errors} />
      ) : (
        <p className="mac-row mac-row-muted">Reload Chord to try loading it again.</p>
      )}
    </GroupCard>
  );
}

export function ChordLibrary({
  packages,
  unloaded = [],
  errors = {},
  apps,
  search = "",
  onReorder,
}: {
  packages: LibraryPackage[];
  /**
   * Third-party packages with nothing loaded, listed first: those waiting for approval, and
   * approved ones that failed to load. They have no chords and don't reorder.
   */
  unloaded?: ThirdPartyPackage[];
  /** Problems from the last reload, by package name. */
  errors?: Record<string, string[]>;
  apps: Record<string, DesktopAppMetadata>;
  search?: string;
  /** Save the new package order. */
  onReorder?: (order: string[]) => void;
}) {
  const hintId = useId();
  const listRef = useRef<HTMLTableElement>(null);
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(new Set());
  function toggle(name: string) {
    setExpanded((previous) => {
      const next = new Set(previous);
      if (!next.delete(name)) next.add(name);
      return next;
    });
  }
  // Pointer moves read and update this without waiting for a render; `dragging` mirrors it.
  const dragRef = useRef<DragState | null>(null);
  const [dragging, setDragging] = useState<{ name: string; drop?: Drop } | null>(null);
  const [announcement, setAnnouncement] = useState("");
  const visible = useMemo(() => searchPackages(packages, search), [packages, search]);
  // Found chords show without a click, until their card is closed or the search changes.
  const disclosesMatches =
    visible.reduce((count, entry) => count + (entry.matches?.length ?? 0), 0) <=
    MAX_DISCLOSED_MATCHES;
  const [toggledMatches, setToggledMatches] = useState<{ search: string; names: string[] }>({
    search: "",
    names: [],
  });
  const toggledNames = toggledMatches.search === search ? toggledMatches.names : [];
  const isOpen = (entry: LibraryPackage) =>
    entry.matches
      ? disclosesMatches !== toggledNames.includes(entry.name)
      : expanded.has(entry.name);
  const toggleEntry = (entry: LibraryPackage) => {
    if (!entry.matches) return toggle(entry.name);
    setToggledMatches({
      search,
      names: toggledNames.includes(entry.name)
        ? toggledNames.filter((name) => name !== entry.name)
        : [...toggledNames, entry.name],
    });
  };
  // Waiting for approval first, then failed; alphabetical within each.
  const visibleUnloaded = useMemo(
    () =>
      unloaded
        .filter((pkg) => matchesSearch([pkg.name, pkg.path], search))
        .toSorted(
          (a, b) => Number(a.approved) - Number(b.approved) || a.name.localeCompare(b.name),
        ),
    [unloaded, search],
  );
  const preview = useMemo(
    () => (dragging?.drop ? applyPackageOrder(visible, dragging.drop.order) : visible),
    [dragging?.drop, visible],
  );
  // Reordering a filtered list would be confusing, so drag handles need the full list.
  const canReorder = !!onReorder && canReorderPackages(packages, search);

  function save(name: string, { target, place, order }: Drop) {
    onReorder?.(order);
    setAnnouncement(`Moved ${name} ${place === "before" ? "above" : "below"} ${target}.`);
  }

  /** Read the card positions from their containers, independent of card animations. */
  function cards() {
    const anchors = listRef.current?.querySelectorAll<HTMLElement>("[data-package]") ?? [];
    return Array.from(anchors, (anchor) => ({
      card: anchor.firstElementChild as HTMLElement,
      name: anchor.dataset.package!,
      top: anchor.getBoundingClientRect().top,
    }));
  }

  /** Move the other cards aside as the lifted card's center passes their midpoint. */
  function findDrop(drag: DragState): Drop | undefined {
    const all = cards();
    const lifted = all.find((entry) => entry.name === drag.name);
    if (!lifted) return undefined;
    const centre = drag.y - drag.grab + lifted.card.offsetHeight / 2;
    const others = all.filter((entry) => entry.name !== drag.name);
    const slot = others.filter((entry) => entry.top + entry.card.offsetHeight / 2 < centre).length;
    const target = others[Math.min(slot, others.length - 1)];
    if (!target) return undefined;
    const place: DropPlace = slot < others.length ? "before" : "after";
    const order = movePackage(packages, drag.name, target.name, place);
    return order && { target: target.name, place, order };
  }

  /** Keeps the lifted card under the pointer, wherever its slot in the list is now. */
  function follow() {
    const drag = dragRef.current;
    const lifted = drag && cards().find((entry) => entry.name === drag.name);
    if (!drag || !lifted) return;
    lifted.card.style.transform = `translateY(${drag.y - drag.grab - lifted.top}px) scale(1.015)`;
  }

  function track() {
    const drag = dragRef.current;
    if (!drag) return;
    const drop = findDrop(drag);
    const previousOrder = drag.drop?.order;
    if (
      drop?.order.length !== previousOrder?.length ||
      drop?.order.some((name, index) => name !== previousOrder?.[index])
    ) {
      // Note where the other cards are now, so they can slide from there to their new places.
      slideFrom.current = new Map(
        cards()
          .filter((entry) => entry.name !== drag.name)
          .map((entry) => [entry.name, entry.card.getBoundingClientRect().top]),
      );
      drag.drop = drop;
      setDragging({ name: drag.name, drop });
    }
    follow();
  }

  function autoScroll() {
    const drag = dragRef.current;
    if (!drag) return;
    const step = autoScrollStep(drag);
    const before = drag.scroller.scrollTop;
    drag.scroller.scrollTop += step;
    // Stop at rest or at either end; the next pointer move starts it again.
    drag.frame =
      step !== 0 && drag.scroller.scrollTop !== before
        ? requestAnimationFrame(autoScroll)
        : undefined;
  }

  function end(commit: boolean) {
    const drag = dragRef.current;
    if (!drag) return;
    dragRef.current = null;
    if (drag.frame !== undefined) cancelAnimationFrame(drag.frame);
    // Settle the lifted card into its slot.
    const lifted = cards().find((entry) => entry.name === drag.name)?.card;
    if (lifted) {
      lifted.style.transition = "transform 180ms ease";
      lifted.style.transform = "";
      lifted.addEventListener("transitionend", () => (lifted.style.transition = ""), {
        once: true,
      });
    }
    setDragging(null);
    if (commit && drag.drop) save(drag.name, drag.drop);
  }

  function startDrag(event: PointerEvent<HTMLButtonElement>, entry: LibraryPackage) {
    if (event.button !== 0 || dragRef.current) return;
    // Keep the press from selecting text or starting a native drag.
    event.preventDefault();
    const card = event.currentTarget.closest<HTMLElement>("[data-package]");
    dragRef.current = {
      name: entry.name,
      pointerId: event.pointerId,
      y: event.clientY,
      grab: event.clientY - (card?.getBoundingClientRect().top ?? event.clientY),
      scroller: scrollParent(event.currentTarget),
    };
    setDragging({ name: entry.name });
  }

  function moveDrag(y: number) {
    const drag = dragRef.current;
    if (!drag) return;
    drag.y = y;
    track();
    if (drag.frame === undefined) autoScroll();
  }

  /** Arrow keys on a focused handle move its package one place. */
  function stepDrag(event: KeyboardEvent<HTMLButtonElement>, entry: LibraryPackage) {
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    event.preventDefault();
    const up = event.key === "ArrowUp";
    const target = packages[packages.findIndex((pkg) => pkg.name === entry.name) + (up ? -1 : 1)];
    if (!target) return;
    const place: DropPlace = up ? "before" : "after";
    const order = movePackage(packages, entry.name, target.name, place);
    if (!order) return;
    // Moving the row can blur its handle, so render the new order now and focus it again.
    const handle = event.currentTarget;
    flushSync(() => save(entry.name, { target: target.name, place, order }));
    handle.focus();
  }

  const isDragging = dragging !== null;
  // Slide the other cards from where they were to their new places, like a macOS list.
  const slideFrom = useRef<Map<string, number> | null>(null);
  useLayoutEffect(() => {
    const from = slideFrom.current;
    slideFrom.current = null;
    if (from) {
      for (const { card, name } of cards()) {
        const before = from.get(name);
        if (before === undefined) continue;
        const delta = before - card.getBoundingClientRect().top;
        if (!delta) continue;
        card.style.transition = "none";
        card.style.transform = `translateY(${delta}px)`;
        requestAnimationFrame(() => {
          card.style.transition = "transform 200ms cubic-bezier(0.2, 0.8, 0.2, 1)";
          card.style.transform = "";
        });
      }
    }
    follow();
  }, [dragging]);
  useEffect(() => {
    if (!isDragging) return;
    if (!canReorder) {
      end(false);
      return;
    }
    const cancel = (event: globalThis.KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      end(false);
    };
    // The window follows the pointer, not the handle: the list moves the held card as it
    // reorders, and a moved element loses its pointer capture.
    const move = (event: globalThis.PointerEvent) => {
      if (event.pointerId === dragRef.current?.pointerId) moveDrag(event.clientY);
    };
    const up = (event: globalThis.PointerEvent) => {
      if (event.pointerId === dragRef.current?.pointerId) end(true);
    };
    const lost = (event: globalThis.PointerEvent) => {
      if (event.pointerId === dragRef.current?.pointerId) end(false);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", lost);
    // Scrolling moves cards under a resting pointer, so the drop target can change.
    window.addEventListener("scroll", track, { capture: true, passive: true });
    window.addEventListener("keydown", cancel, true);
    return () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", lost);
      window.removeEventListener("scroll", track, { capture: true });
      window.removeEventListener("keydown", cancel, true);
    };
  });

  function renderCard(entry: LibraryPackage) {
    const app = entry.appId ? apps[entry.appId] : undefined;
    const needsKeys = entry.placeholders.some(placeholderNeedsKeys);
    const hasErrors = !!entry.errors && entry.errors.length > 0;
    return (
      <div data-package={entry.name}>
        <GroupCard
          icon={<PackageIcon entry={entry} app={app} />}
          title={packageTitle(entry, app)}
          subtitle={
            (hasErrors || needsKeys) && (
              <>
                {hasErrors && <span className="text-destructive">Some files didn&apos;t load</span>}
                {hasErrors && needsKeys && " · "}
                {needsKeys && (
                  <span className="text-amber-700 dark:text-amber-300">Needs keys</span>
                )}
              </>
            )
          }
          count={
            entry.matches
              ? `${entry.matches.length} of ${plural(entry.chords.length, "chord")}`
              : plural(entry.chords.length, "chord")
          }
          chevron="down"
          headerLabel={`Show ${entry.name} chords`}
          listLabel={`${entry.name} details`}
          open={isOpen(entry)}
          dragging={dragging?.name === entry.name}
          onOpenChange={() => toggleEntry(entry)}
          edge={
            canReorder && (
              // The shared Button drops `title` and handles presses itself.
              <button
                type="button"
                className="mac-handle"
                aria-label={`Reorder ${entry.name}`}
                aria-describedby={hintId}
                title="Drag to reorder"
                onPointerDown={(event) => startDrag(event, entry)}
                onKeyDown={(event) => stepDrag(event, entry)}
              >
                <GripVertical size={14} strokeWidth={1.8} aria-hidden="true" />
              </button>
            )
          }
          actions={
            <PackageActions name={entry.name} repo={entry.repo} thirdParty={entry.thirdParty} />
          }
        >
          {/* A search's few chords and the whole list each start drawing afresh. */}
          <PackageContents key={entry.matches ? "matches" : "all"} entry={entry} apps={apps} />
        </GroupCard>
      </div>
    );
  }

  return (
    <section aria-label="Chord packages">
      <p className="sr-only" role="status">
        {plural(visible.length + visibleUnloaded.length, "package")}
      </p>
      {canReorder && (
        <p id={hintId} className="sr-only">
          Drag to reorder, or press the Up or Down arrow key. When two packages define the same
          chord, the higher one runs.
        </p>
      )}
      <p className="sr-only" aria-live="polite">
        {announcement}
      </p>
      {visible.length + visibleUnloaded.length > 0 ? (
        <table
          ref={listRef}
          aria-label="Packages"
          className="mac-card-list w-full table-fixed border-separate border-spacing-0"
          data-dragging={isDragging || undefined}
        >
          <tbody className="[&>tr+tr>td]:pt-2.5">
            {visibleUnloaded.map((pkg) => (
              <tr key={`unloaded:${pkg.identity}`}>
                <td className="p-0">
                  <UnloadedPackageCard pkg={pkg} errors={errors[pkg.name]} />
                </td>
              </tr>
            ))}
            {preview.map((entry) => (
              <tr key={`package:${entry.name}`}>
                <td className="p-0">{renderCard(entry)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <div className="mac-list">
          <div className="px-4 py-8 text-center">
            <Package className="mx-auto mb-3 size-7 opacity-40" strokeWidth={1.4} />
            <p>
              {packages.length + unloaded.length === 0
                ? "Your package library is empty"
                : "Nothing matches your search"}
            </p>
            <p className="mac-row-subtitle mt-1">
              {packages.length + unloaded.length === 0
                ? "Use Browse Chords to find a package."
                : "Try a package, an app, or a chord's name or keys."}
            </p>
          </div>
        </div>
      )}
    </section>
  );
}
