import { InstantModeModifier } from '@chord/dev.improve.chord.lib.typeshare';
import { desktopPlatform } from '#desktop-platform';

type DesktopPlatform = typeof desktopPlatform;

/** The keys Settings offers for Instant Mode, in the order macOS lists modifiers. */
export const INSTANT_MODE_MODIFIERS = [
	InstantModeModifier.Meta,
	InstantModeModifier.Shift,
	InstantModeModifier.Alt,
	InstantModeModifier.Control,
] as const;

/** As `InstantModeModifier::default` in Rust: Command on macOS, Ctrl elsewhere. */
export function defaultInstantModeModifier(platform: DesktopPlatform = desktopPlatform): InstantModeModifier {
	return platform === 'macos' ? InstantModeModifier.Meta : InstantModeModifier.Control;
}

/** The Instant Mode key as its keycap names it on this platform, such as Command or Ctrl. */
export function instantModeModifierName(modifier: InstantModeModifier, platform: DesktopPlatform = desktopPlatform): string {
	const mac = platform === 'macos';
	switch (modifier) {
		case InstantModeModifier.Meta:
			return mac ? 'Command' : platform === 'windows' ? 'Windows' : 'Super';
		case InstantModeModifier.Shift:
			return 'Shift';
		case InstantModeModifier.Alt:
			return mac ? 'Option' : 'Alt';
		case InstantModeModifier.Control:
			return mac ? 'Control' : 'Ctrl';
	}
}

/** The name with the key's symbol before it on macOS, as in its menus: "⌘ Command". */
export function instantModeModifierLabel(modifier: InstantModeModifier, platform: DesktopPlatform = desktopPlatform): string {
	const name = instantModeModifierName(modifier, platform);
	if (platform !== 'macos') return name;
	const symbol = {
		[InstantModeModifier.Meta]: '⌘',
		[InstantModeModifier.Shift]: '⇧',
		[InstantModeModifier.Alt]: '⌥',
		[InstantModeModifier.Control]: '⌃',
	}[modifier];
	return `${symbol} ${name}`;
}
