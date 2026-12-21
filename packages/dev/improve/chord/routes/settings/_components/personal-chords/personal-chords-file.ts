import { ALL_APPS_PATHSLUG, chordsFileAppId } from "@chord/dev.improve.chord.lib.state/chords-file";
import { desktopPlatform } from "@chord/dev.improve.chord.lib.state/desktop-platform";

export { ALL_APPS_PATHSLUG, chordsFileAppId };

const filename = `${desktopPlatform}.toml`;

/** The file for an app's chords, or for chords that work in every app when `appId` is empty. */
export function chordsFilePathslug(appId: string): string {
  const trimmed = appId.trim();
  return trimmed === "" ? ALL_APPS_PATHSLUG : `chords/${trimmed.replaceAll(".", "/")}/${filename}`;
}

/** Bundle IDs use letters, digits, hyphens, and periods; underscores appear in claimed IDs. */
export function isValidAppId(appId: string): boolean {
  return /^[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)*$/.test(appId.trim());
}

/** Mirrors the backend's check for folder names in `~/.chord/packages`. */
export function isValidPackageDirname(dirname: string): boolean {
  return /^[A-Za-z0-9][A-Za-z0-9._-]{0,99}$/.test(dirname);
}

export function describeChordsFile(pathslug: string): { title: string; appId?: string } {
  if (pathslug.replaceAll("\\", "/") === ALL_APPS_PATHSLUG) return { title: "Every app" };
  const appId = chordsFileAppId(pathslug);
  return appId ? { title: appId, appId } : { title: pathslug.replace(/^chords\//, "") };
}

export function newChordsFileContents(appId: string): string {
  const trimmed = appId.trim();
  const launch =
    desktopPlatform === "macos"
      ? "open -a Notes"
      : desktopPlatform === "linux"
        ? "xdg-open ."
        : "start .";
  const shortcut = desktopPlatform === "macos" ? "cmd+n" : "ctrl+n";
  if (trimmed === "") {
    return `name = "Personal"

# Chords that start with a symbol or a digit from 1 to 9 work in every app, for example:
#   "/n" = { name = "Open", shell = "${launch}" }
[chords]
`;
  }
  return `name = ${JSON.stringify(trimmed)}

# Chords for ${trimmed}. Each key is the sequence you type, for example:
#   nw = { name = "New Window", shortcut = "${shortcut}" }
[chords]
`;
}
