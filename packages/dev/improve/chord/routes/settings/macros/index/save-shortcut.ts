import { desktopPlatform } from "@chord/dev.improve.chord.lib.state/desktop-platform";

/** ⌘Enter on macOS, Ctrl+Enter elsewhere. */
export function isSaveShortcut(
  event: { key: string; metaKey: boolean; ctrlKey: boolean },
  platform: typeof desktopPlatform = desktopPlatform,
) {
  return event.key === "Enter" && (platform === "macos" ? event.metaKey : event.ctrlKey);
}
