import { expect, test } from "bun:test";
import { renderToString } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@chord/com.npmjs.tanstack__react-query";
import type { PersonalPackages } from "@chord/dev.improve.chord.api.taurpc";
import type {
  DesktopAppMetadata,
  PersonalPackageState,
} from "@chord/dev.improve.chord.lib.typeshare";
import { stubWindow } from "@chord/dev.improve.chord.lib.state/test-window";

stubWindow();
const { PersonalChordsContent } = await import("#personal-chords");

const root = "/Users/me/.chord/packages";

function render(
  listing: PersonalPackages,
  {
    states = listing.packages.map(({ dirname }) => ({ dirname, name: dirname })),
    errors = {},
    apps,
  }: {
    states?: PersonalPackageState[];
    errors?: Record<string, string[]>;
    apps?: Record<string, DesktopAppMetadata>;
  } = {},
) {
  const client = new QueryClient();
  return renderToString(
    <QueryClientProvider client={client}>
      <PersonalChordsContent
        listing={listing}
        states={states}
        errors={errors}
        appIds={["com.apple.finder"]}
        apps={apps}
      />
    </QueryClientProvider>,
  ).replaceAll("<!-- -->", "");
}

function pkg(dirname: string, files: string[]) {
  return { dirname, path: `${root}/${dirname}`, files };
}

test("packages list their files with Edit buttons and leave editors closed initially", () => {
  const html = render({
    root,
    packages: [
      pkg("alpha", ["chords/shared.toml"]),
      pkg("default", ["chords/com/apple/finder/macos.toml", "chords/macos.toml"]),
    ],
  });
  // Each file is its own card, showing which package folder it's in.
  expect(html).toContain('aria-label="Chords files in alpha"');
  expect(html).toContain('aria-label="Chords files in default"');
  expect(html).toContain(">com.apple.finder</span>");
  expect(html).toContain(">Every app</span>");
  // Each file is a row that opens it in the editor.
  expect(html).toContain('aria-label="Edit chords/com/apple/finder/macos.toml"');
  expect(html).toContain('aria-label="Edit chords/macos.toml"');
  // Files are added from Add File, which picks the package, so cards carry no menu.
  expect(html).toContain("Add File");
  expect(html).not.toContain('aria-label="Loading editor"');
  expect(html).not.toContain(">Save</button>");
  expect(html).not.toContain("Unsaved");
  // New files are added from a sheet, which stays closed until Add File is pressed.
  expect(html).not.toContain('aria-label="Package for the new chords file"');
});

test("app files show the app's name when Chord knows it", () => {
  const html = render(
    { root, packages: [pkg("default", ["chords/com/apple/finder/macos.toml"])] },
    { apps: { "com.apple.finder": { bundleId: "com.apple.finder", displayName: "Finder" } } },
  );
  expect(html).toContain('mac-row-title">Finder</span>');
  expect(html).toContain("chords/com/apple/finder/macos.toml");
});

test("folders that failed to load and files with load errors are reported per package", () => {
  const html = render(
    { root, packages: [pkg("broken", []), pkg("default", ["chords/macos.toml"])] },
    {
      states: [
        { dirname: "broken", error: "package source chords/macos.toml must be valid UTF-8" },
        { dirname: "default", name: "default" },
      ],
      errors: { default: ["Failed to compile chords/macos.toml: file vscode.js not found"] },
    },
  );
  expect(html).toContain("must be valid UTF-8");
  expect(html).toContain("file vscode.js not found");
  expect(html.match(/didn&#x27;t load on the last reload/g)).toHaveLength(2);
});

test("with no packages the page offers to create one", () => {
  const html = render({ root, packages: [] });
  expect(html).toContain("No packages yet");
  expect(html).toContain("New Package");
  expect(html).not.toContain('aria-label="Loading editor"');
});
