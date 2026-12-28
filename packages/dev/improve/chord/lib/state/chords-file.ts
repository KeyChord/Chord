import { desktopPlatform } from '#desktop-platform';

/** Chords in this file work in every app (when they start with a symbol or 1-9). */
export const ALL_APPS_PATHSLUG = `chords/${desktopPlatform}.toml`;

/** Whether this is a file of a package bundled inside another, whose chords don't run there. */
export function isBundledChordsFile(pathslug: string): boolean {
	return /^chords[\\/]@/.test(pathslug);
}

/**
 * Mirrors the backend's `chords_file_app_id`: `chords/com/apple/finder/macos.toml` applies to
 * `com.apple.finder`. Root and bundled (`chords/@scope/…`) files apply to no app.
 */
export function chordsFileAppId(pathslug: string): string | undefined {
	const match = /^chords\/(.+)\/(?:macos|linux|windows)\.toml$/.exec(pathslug.replaceAll('\\', '/'));
	if (!match?.[1] || match[1].startsWith('@')) return undefined;
	return match[1].replaceAll('/', '.');
}
