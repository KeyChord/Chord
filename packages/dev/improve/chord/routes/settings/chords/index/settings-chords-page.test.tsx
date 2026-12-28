import { expect, test } from "bun:test";
import { renderToString } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@chord/com.npmjs.tanstack__react-query";
import type {
  ChordPackage,
  ChordPackageManagerState,
  DesktopAppManagerState,
  GitRepo,
  ThirdPartyPackage,
} from "@chord/dev.improve.chord.lib.typeshare";
import { stubWindow } from "@chord/dev.improve.chord.lib.state/test-window";

stubWindow();
const { SettingsChordsPageContent } = await import("#settings-chords-page");
const {
  applyPackageOrder,
  ChordKeys,
  ChordLibrary,
  listLibraryChords,
  listLibraryPackages,
  movePackage,
  PackageContents,
  packageTitle,
  searchPackages,
} = await import("#chord-library");
const { listPlaceholders, PackagePlaceholders } =
  await import("@chord/dev.improve.chord.routes.settings._components.package-placeholders");

function pkg(name: string): ChordPackage {
  return {
    name,
    chordsFiles: [],
    globalChords: [],
    compiledChordsFiles: {
      "chords/macos.toml": {
        name,
        pathslug: "chords/macos.toml",
        meta: {},
        handlers: [],
        executables: [],
        placeholders: [],
        chordHints: [],
        chords: [
          {
            name: `${name} action`,
            rawTrigger: "/t",
            trigger: { keys: ["/", "t"] },
            index: 0,
            actions: [],
            fallback: false,
          },
        ],
      },
    },
  };
}

function render(
  packages: ChordPackage[],
  thirdPartyPackages: ThirdPartyPackage[] = [],
  {
    repos = [],
    errors = {},
    desktopApps,
  }: {
    repos?: GitRepo[];
    errors?: Record<string, string[]>;
    desktopApps?: DesktopAppManagerState;
  } = {},
) {
  const state: ChordPackageManagerState = {
    packages,
    errors,
    thirdPartyPackages,
    builtinPackages: [],
    personalPackages: [{ dirname: "work", name: "@me/work" }],
    packageRepos: Object.fromEntries(repos.map((repo) => [`@keychord/${repo.name}`, repo.slug])),
  };
  const client = new QueryClient();
  for (const [id, value] of Object.entries({
    "chord-package-manager": state,
    settings: { defaultGlobalPrefixForPlaceholders: ";" },
  })) {
    client.setQueryData([`tauri-state:${id}`], { [id]: value });
  }
  client.setQueryData(["personal-packages"], {
    root: "/Users/me/.chord/packages",
    packages: [
      { dirname: "work", path: "/Users/me/.chord/packages/work", files: ["chords/macos.toml"] },
    ],
  });
  return renderToString(
    <QueryClientProvider client={client}>
      <SettingsChordsPageContent
        chordPackageManagerData={state}
        desktopAppManagerData={desktopApps}
        gitReposData={{
          repos: Object.fromEntries(repos.map((repo) => [repo.slug, repo])),
        }}
      />
    </QueryClientProvider>,
  ).replaceAll("<!-- -->", "");
}

test("Packages lists installed packages while Local Chords keeps personal editing separate", () => {
  const packages = [pkg("@keychord/finder"), pkg("@me/work"), pkg("@keychord/terminal")];
  const rows = listLibraryPackages(packages, {});
  expect(rows.map((row) => row.name)).toEqual([
    "@keychord/finder",
    "@me/work",
    "@keychord/terminal",
  ]);
  expect(packages[0]?.name).toBe("@keychord/finder");
  const html = render(packages);
  expect(html).toContain('role="tablist"');
  expect(html).toMatch(/role="tab"[^>]*aria-selected="true"[^>]*>Packages</);
  expect(html).toMatch(/role="tab"[^>]*>Local Chords</);
  expect(html).toContain("Default global prefix for placeholders");
  expect(html).toMatch(/<input[^>]+maxLength="1"[^>]+value=";"/i);
  expect(html).toContain("2 packages");
  expect(html).toContain('aria-label="Show @keychord/finder chords"');
  expect(html).not.toContain('aria-label="Show @me/work chords"');
  expect(html).toContain('aria-label="Local Chords"');
  expect(html).toContain('aria-label="Edit chords/macos.toml"');
  expect(html).not.toContain('title="@me/work action"');
  expect(html).not.toContain('title="@keychord/finder action"');
});

test("an installed app that a package marked for a relaunch gets a button", () => {
  const html = render([pkg("@keychord/chords-spotify")], [], {
    desktopApps: {
      appsNeedingRelaunch: ["com.spotify.client", "com.example.not-installed"],
      appsMetadata: {
        "com.spotify.client": { bundleId: "com.spotify.client", displayName: "Spotify" },
      },
    },
  });
  expect(html).toContain("Spotify needs a relaunch");
  expect(html).toContain('aria-label="Relaunch Spotify"');
  expect(html).not.toContain("com.example.not-installed");
});

test("Local Chords remains editable when no external packages are installed", () => {
  const html = render([pkg("@me/work")]);
  expect(html).not.toContain('aria-label="Show @me/work chords"');
  expect(html).toContain("Your package library is empty");
  expect(html).toMatch(/role="tab"[^>]*>Local Chords</);
  expect(html).toContain('aria-label="Edit chords/macos.toml"');
});

test("a large package opens with its first chords and leaves room for the rest", () => {
  const open = (counts: number[]) => {
    const source = pkg("@keychord/large");
    const file = source.compiledChordsFiles["chords/macos.toml"]!;
    source.compiledChordsFiles = Object.fromEntries(
      counts.map((count, app) => {
        const pathslug = `chords/com/example/app${app}/macos.toml`;
        const chords = Array.from({ length: count }, (_, index) => ({
          ...file.chords[0]!,
          index,
          name: `App ${app} chord ${index}`,
        }));
        return [pathslug, { ...file, pathslug, chords }];
      }),
    );
    const [entry] = listLibraryPackages([source], {});
    const html = renderToString(
      <QueryClientProvider client={new QueryClient()}>
        <PackageContents entry={entry!} apps={{}} />
      </QueryClientProvider>,
    );
    return {
      rows: html.match(/<tr data-chord/g)?.length ?? 0,
      heights: Array.from(
        html.matchAll(/<tr aria-hidden="true" style="height:(\d+)px"/g),
        (match) => Number(match[1]),
      ),
      html,
    };
  };

  // Up to 200 chords, every row is there at once.
  expect(open([150, 50])).toMatchObject({ rows: 200, heights: [] });

  // Above that, the page is as tall as with every row: 46 pixels each.
  const large = open([60, 215]);
  expect(large.html).toContain('title="App 0 chord 59"');
  expect(large.html).toContain('title="App 1 chord 0"');
  expect(large.html).not.toContain('title="App 1 chord 214"');
  expect(large.heights.reduce((sum, height) => sum + height, 0)).toBe((275 - large.rows) * 46);
  expect(large.rows).toBeLessThan(150);
});

test("an empty personal package stays editable in Local Chords", () => {
  const empty = { ...pkg("@me/work"), compiledChordsFiles: {} };
  const html = render([pkg("@keychord/finder"), empty]);
  expect(html).not.toContain('aria-label="Show @me/work chords"');
  expect(html).toContain('aria-label="Edit chords/macos.toml"');
  expect(html).toContain("Add File");
});

test("a package awaiting approval is listed first among the others, with nothing loaded", () => {
  const html = render(
    [pkg("@keychord/finder")],
    [
      {
        name: "@untrusted/test",
        path: "/Users/me/.chord/packages/downloaded",
        identity: "location-identity",
        approved: false,
      },
    ],
  );
  expect(html).toContain("Awaiting approval");
  expect(html).toContain('aria-label="Review @untrusted/test for approval"');
  expect(html).toContain('title="/Users/me/.chord/packages/downloaded"');
  expect(html).toContain("~/.chord/packages/downloaded");
  expect(html).not.toContain('aria-label="Show @untrusted/test chords"');
  // One package alone needs no Approve All.
  expect(html).not.toContain("Approve All");
  // The Packages segment flags packages waiting for review, and they come first on its tab.
  expect(html).toMatch(/role="tab"[^>]*>Packages<span[^>]*aria-label="1 awaiting approval"/);
  const list = html.indexOf('aria-label="Packages"');
  expect(list).toBeGreaterThan(-1);
  expect(html.indexOf('data-pending="location-identity"')).toBeGreaterThan(list);
  expect(html.indexOf('data-pending="location-identity"')).toBeLessThan(
    html.indexOf('aria-label="Show @keychord/finder chords"'),
  );
});

test("an approved third-party package is an ordinary card with Revoke Approval in its menu", () => {
  const html = render(
    [pkg("test")],
    [
      {
        name: "test",
        path: "/Users/me/.chord/packages/test",
        identity: "test-identity",
        approved: true,
      },
    ],
  );
  expect(html).toContain('aria-label="Show test chords"');
  expect(html).toContain('aria-label="More actions for test"');
  expect(html).not.toContain("awaiting approval");
  expect(html).not.toContain("mac-group-warning");
});

test("an approved third-party package that didn't load stays listed with why", () => {
  const html = render(
    [],
    [{ name: "broken", path: "/p/broken", identity: "broken", approved: true }],
    { errors: { broken: ["Failed to read chords/macos.toml"] } },
  );
  expect(html).toContain("Approved · didn&#x27;t load");
  expect(html).toContain('aria-label="More actions for broken"');
});

test("packages awaiting approval stay alphabetized and can be approved together", () => {
  const html = render(
    [pkg("@keychord/finder")],
    ["zeta", "gamma", "alpha", "delta", "beta"].map((name) => ({
      name,
      path: `/p/${name}`,
      identity: name,
      approved: false,
    })),
  );
  expect(html).toContain("5 packages await approval");
  expect(html).toContain("Approve All…");
  const order = ["alpha", "beta", "delta", "gamma", "zeta"].map((name) =>
    html.indexOf(`aria-label="Review ${name} for approval"`),
  );
  expect(order.every((index) => index >= 0)).toBe(true);
  expect(order).toEqual(order.toSorted((a, b) => a - b));
  expect(html.indexOf("Approve All…")).toBeLessThan(order[0]!);
});

test("a package installed from GitHub opens its repository from its card", () => {
  const repo: GitRepo = {
    owner: "KeyChord",
    name: "chords-finder",
    slug: "KeyChord/chords-finder",
    url: "https://github.com/KeyChord/chords-finder",
    localAbspath: "/Users/me/.chord/packages/.sources/github.com/keychord/chords-finder/abc",
    headShortSha: "abc1234",
    preRelease: true,
  };
  const html = render([pkg("@keychord/chords-finder"), pkg("@keychord/local")], [], {
    repos: [repo],
  });
  expect(html).toContain('aria-label="Open KeyChord/chords-finder on GitHub"');
  expect(html).toContain('aria-label="More actions for @keychord/chords-finder"');
  // A package from elsewhere has nothing to open or remove.
  expect(html).not.toContain('aria-label="More actions for @keychord/local"');
});

test("with nothing to review, the installation instructions stay under Other sources", () => {
  const html = render([]);
  expect(html).not.toContain("Approve All");
  expect(html).toContain("Install a third-party package");
  expect(html).toContain("~/.chord/packages/&lt;name&gt;");
});

test("each package aggregates its chord count and app scopes", () => {
  const source = pkg("finder");
  const pathslug = "chords/com/apple/finder/macos.toml";
  source.compiledChordsFiles[pathslug] = {
    ...source.compiledChordsFiles["chords/macos.toml"]!,
    pathslug,
    name: "Finder",
  };
  const empty = { ...pkg("empty"), compiledChordsFiles: {} };
  const rows = listLibraryPackages([source, empty], {});
  expect(rows).toHaveLength(2);
  expect(rows[0]?.chords).toHaveLength(2);
  expect(rows[0]?.appLabels).toEqual(["Every app", "Finder"]);
  expect(rows[0]?.appId).toBeUndefined();
  expect(rows[1]?.chords).toHaveLength(0);
});

test("search finds packages by name, and chords by name or the keys they start with", () => {
  const source = pkg("finder");
  const file = source.compiledChordsFiles["chords/macos.toml"]!;
  const chord = file.chords[0]!;
  file.chords = [
    { ...chord, index: 0, name: "New Window", rawTrigger: "/s" },
    { ...chord, index: 1, name: "Move to Trash", rawTrigger: "Mt" },
  ] as typeof file.chords;
  const packages = listLibraryPackages([source, { ...pkg("empty"), compiledChordsFiles: {} }], {});
  const found = (search: string) =>
    searchPackages(packages, search).map((entry) => [
      entry.name,
      entry.matches?.map((row) => row.chord.name),
    ]);
  const name = packages[0]!.name;
  expect(found("finder")).toEqual([[name, undefined]]);
  expect(found("trash")).toEqual([[name, ["Move to Trash"]]]);
  expect(found("/s")).toEqual([[name, ["New Window"]]]);
  expect(found("Mt")).toEqual([[name, ["Move to Trash"]]]);
  expect(found("mt")).toEqual([]);
  expect(found("nothing like this")).toEqual([]);
  // "Every app" is a label for global chords, not an app someone looks for.
  expect(found("every")).toEqual([]);
  expect(searchPackages(packages, " ")).toBe(packages);
});

test("a search that finds chords shows just those, without opening the package by hand", () => {
  const source = pkg("finder");
  const file = source.compiledChordsFiles["chords/macos.toml"]!;
  const chord = file.chords[0]!;
  file.chords = [
    { ...chord, index: 0, name: "New Window", rawTrigger: "/s" },
    { ...chord, index: 1, name: "Move to Trash", rawTrigger: "Mt" },
  ] as typeof file.chords;
  const packages = listLibraryPackages([source], {});
  const html = renderToString(
    <QueryClientProvider client={new QueryClient()}>
      <ChordLibrary packages={packages} apps={{}} search="trash" />
    </QueryClientProvider>,
  ).replaceAll("<!-- -->", "");
  expect(html).toContain("1 of 2 chords");
  expect(html).toContain(`aria-label="${source.name} details"`);
  expect(html).toMatch(/<table[^>]*aria-label="Every app chords"/);
  expect(html).toContain("Move to Trash");
  expect(html).not.toContain("New Window");
});

test("a package bundled inside another adds no chords or placeholders to it", () => {
  const chess = pkg("@keychord/chords-com.apple.Chess");
  const file = chess.compiledChordsFiles["chords/macos.toml"]!;
  const own = "chords/com/apple/Chess/macos.toml";
  const bundled = "chords/@keychord/chords-menu/chords/macos.toml";
  chess.compiledChordsFiles = {
    [own]: { ...file, pathslug: own, name: "Chess" },
    [bundled]: {
      ...file,
      pathslug: bundled,
      placeholders: [{ name: "<>", label: "Menu bar prefix", default: "b" }],
    },
  };
  const [row] = listLibraryPackages([chess], {});
  expect(row?.chords.map((chord) => chord.pathslug)).toEqual([own]);
  expect(row?.appId).toBe("com.apple.Chess");
  expect(row?.placeholders).toEqual([]);
});

test("app-scoped chords use friendly names while global chords remain available everywhere", () => {
  const source = pkg("finder");
  const pathslug = "chords/com/apple/finder/macos.toml";
  const file = { ...source.compiledChordsFiles["chords/macos.toml"]!, pathslug, name: "Finder" };
  source.compiledChordsFiles = { [pathslug]: file };
  const fallback = listLibraryChords([source], {});
  expect(fallback[0]?.appId).toBe("com.apple.finder");
  expect(fallback[0]?.appLabel).toBe("Finder");
  const metadata = {
    "com.apple.finder": { bundleId: "com.apple.finder", displayName: "My Finder" },
  };
  expect(listLibraryChords([source], metadata)[0]?.appLabel).toBe("My Finder");
  file.chords.push({
    ...file.chords[0]!,
    name: "New window",
    rawTrigger: "nw",
    trigger: { keys: ["n", "w"] },
  });
  source.globalChords = [
    { packageName: source.name, chordsFilePathslug: pathslug, chord: file.chords[0]! },
  ];
  const global = listLibraryChords([source], metadata);
  expect(global[0]?.appId).toBeUndefined();
  expect(global[0]?.appLabel).toBe("Every app");
  expect(global[1]?.appId).toBe("com.apple.finder");
});

test("packages keep the registry order and can move across previous source groups", () => {
  const names = ["@keychord/chords-chord", "@keychord/raycast", "@keychord/finder"];
  const rows = listLibraryPackages(names.map(pkg), {});
  expect(rows.map((row) => row.name)).toEqual(names);

  expect(movePackage(rows, "@keychord/raycast", "@keychord/chords-chord", "after")).toBeUndefined();
  expect(movePackage(rows, "@keychord/raycast", "@keychord/finder", "before")).toBeUndefined();
  expect(movePackage(rows, "@keychord/finder", "@keychord/finder", "before")).toBeUndefined();
  expect(movePackage(rows, "@keychord/finder", "missing", "before")).toBeUndefined();

  const moved = movePackage(rows, "@keychord/finder", "@keychord/chords-chord", "before");
  expect(moved).toEqual(["@keychord/finder", "@keychord/chords-chord", "@keychord/raycast"]);
  const preview = applyPackageOrder(rows, moved!);
  expect(preview.map((row) => row.name)).toEqual(moved!);
  expect(movePackage(preview, "@keychord/chords-chord", "@keychord/raycast", "after")).toEqual([
    "@keychord/finder",
    "@keychord/raycast",
    "@keychord/chords-chord",
  ]);
});

test("moves among many packages land exactly where they are dropped", () => {
  const names = ["a", "b", "c", "d", "e"];
  const rows = listLibraryPackages(names.map(pkg), {});
  expect(movePackage(rows, "a", "d", "after")).toEqual(["b", "c", "d", "a", "e"]);
  expect(movePackage(rows, "a", "d", "before")).toEqual(["b", "c", "a", "d", "e"]);
  expect(movePackage(rows, "e", "b", "before")).toEqual(["a", "e", "b", "c", "d"]);
  expect(movePackage(rows, "e", "a", "before")).toEqual(["e", "a", "b", "c", "d"]);
  expect(movePackage(rows, "a", "e", "after")).toEqual(["b", "c", "d", "e", "a"]);
});

test("the packages table lists each package's chord count", () => {
  const core = "@keychord/chords-chord";
  const raycast = "@keychord/raycast";
  const finder = "@keychord/finder";
  const html = render([
    { ...pkg(finder), version: "0.4.1" },
    { ...pkg(core), version: "0.0.1" },
    { ...pkg(raycast), version: "1.5.0-beta.2" },
    pkg("unversioned"),
  ]);
  expect(html).toMatch(/<table[^>]*aria-label="Packages"/);
  expect(html.indexOf(`data-package="${finder}"`)).toBeLessThan(
    html.indexOf(`data-package="${core}"`),
  );
  // Each card lists how many chords it defines, not its version, name or repository.
  expect(html).toContain(">1 chord<");
  expect(html).not.toContain("0.4.1");
  expect(html).toContain("the higher one runs.");
  expect(html).toContain(">Raycast</span>");
  for (const name of [finder, core, raycast]) {
    expect(html).toContain(`aria-label="Reorder ${name}"`);
  }
  expect(html).toContain("press the Up or Down arrow key");
});

test("package titles use the app or the name after chords-", () => {
  const entry = (name: string) => listLibraryPackages([pkg(name)], {})[0]!;
  expect(packageTitle(entry("@keychord/chords-spotify"))).toBe("Spotify");
  // A manifest's displayName wins over anything inferred from the name.
  const declared = listLibraryPackages(
    [{ ...pkg("@keychord/chords-com.apple.Safari"), displayName: "Safari" }],
    {},
  )[0]!;
  expect(packageTitle(declared)).toBe("Safari");
  expect(packageTitle(entry("@keychord/chords-com.apple.ActivityMonitor"))).toBe(
    "Activity Monitor",
  );
  expect(packageTitle(entry("@me/work"))).toBe("Work");
  expect(
    packageTitle(entry("@keychord/chords-com.apple.Safari"), {
      bundleId: "com.apple.Safari",
      displayName: "Safari",
    }),
  ).toBe("Safari");
});

test("chord sequences show placeholders as one key", () => {
  const html = renderToString(<ChordKeys sequence="<>ab" />);
  // The whole sequence is one keycap; `<>` stays one token rather than two characters.
  expect(html.match(/<kbd/g)).toHaveLength(1);
  expect(html).toContain('class="caps-space-glyph"');
  expect(html).toContain('data-placeholder="true"');
  expect(html).toContain("&lt;&gt;</span>");
});

test("chord keys show the keys a placeholder stands for", () => {
  const html = renderToString(
    <ChordKeys sequence="<>ab" resolve={(name) => (name === "<>" ? ";s" : undefined)} />,
  );
  expect(html).toContain('aria-label="Caps Lock + Space, then ;sab"');
  expect(html).toContain('data-prefix="true"');
  expect(html).not.toContain("&lt;&gt;");
});

test("placeholders list each token with its keys and default", () => {
  const rift = pkg("@keychord/chords-rift");
  const placeholder = {
    name: "<>",
    label: "Window management prefix",
    default: ";",
    assigned: "-",
  };
  const named = { name: "<mode>" };
  rift.compiledChordsFiles["chords/macos.toml"]!.placeholders = [placeholder, named];
  const entries = listPlaceholders([pkg("@keychord/finder"), rift]);
  expect(entries).toEqual([
    { packageName: "@keychord/chords-rift", pathslug: "chords/macos.toml", placeholder },
    { packageName: "@keychord/chords-rift", pathslug: "chords/macos.toml", placeholder: named },
  ]);

  const section = (rows: typeof entries) =>
    renderToString(
      <QueryClientProvider client={new QueryClient()}>
        <PackagePlaceholders entries={rows} apps={{}} />
      </QueryClientProvider>,
    ).replaceAll("<!-- -->", "");
  const html = section(entries);
  expect(html).toContain("Window management prefix");
  expect(html).toContain("&lt;&gt;");
  expect(html).toContain('text-foreground">&lt;mode&gt;</span>');
  expect(html).toMatch(/Default <code[^>]*>;<\/code>/);
  expect(html).toMatch(/<input[^>]*value="-"/);
  expect(html).toContain("Use default");
  // Nothing to configure, so no section.
  expect(section([])).toBe("");
});

test("placeholders are configured inside their package, not in a separate section", () => {
  const rift = pkg("@keychord/chords-rift");
  rift.compiledChordsFiles["chords/macos.toml"]!.placeholders = [
    { name: "<>", label: "Window management prefix", default: ";" },
  ];
  const unset = pkg("@keychord/chords-menu");
  unset.compiledChordsFiles["chords/macos.toml"]!.placeholders = [{ name: "<mode>" }];
  const rows = listLibraryPackages([rift, unset, pkg("@keychord/finder")], {});
  expect(rows.map((row) => row.placeholders.length)).toEqual([1, 1, 0]);

  const page = render([rift]);
  expect(page).not.toContain("Window management prefix");
  // The package's own card holds them, collapsed until the user opens it.
  expect(page).toMatch(/aria-expanded="false"[^>]*aria-label="Show @keychord\/chords-rift chords"/);

  // Collapsed packages flag a placeholder whose chords stay off until it gets keys.
  const html = renderToString(
    <QueryClientProvider client={new QueryClient()}>
      <ChordLibrary packages={rows} apps={{}} />
    </QueryClientProvider>,
  ).replaceAll("<!-- -->", "");
  expect(html.match(/Needs keys/g)).toHaveLength(1);
  // Placeholder fields render only once their package is expanded.
  expect(html).not.toContain("Window management prefix");
  // Without onReorder, there is nothing to reorder.
  expect(html).not.toContain('aria-label="Reorder ');
});

test("a personal package's placeholders are configured in Local Chords", () => {
  const work = pkg("@me/work");
  work.compiledChordsFiles["chords/macos.toml"]!.placeholders = [{ name: "<mode>" }];
  const html = render([work]);
  expect(html).toContain("Placeholders in work");
  expect(html).toContain("No default: its chords are off until you choose keys");
});

test("library keycaps name the configured activation before the chord sequence", () => {
  const keys = { leader: "ShiftLeft", push: "Digit7" };
  const pair = renderToString(<ChordKeys sequence="ab" activationKeys={keys} />);
  expect(pair).toContain('aria-label="Left Shift + 7, then ab"');
  expect(pair).not.toContain("caps-space-glyph");
});
