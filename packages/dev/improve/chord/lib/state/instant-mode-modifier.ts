import { InstantModeModifier } from '@chord/dev.improve.chord.lib.typeshare';
import { desktopPlatform } from '#desktop-platform';

type DesktopPlatform = typeof desktopPlatform;

/** A modifier, as KeyboardEvent.code spells it before its side. */
type ModifierFamily = 'Meta' | 'Shift' | 'Alt' | 'Control';
type Side = 'Left' | 'Right';

const parts: Record<InstantModeModifier, [ModifierFamily, Side | undefined]> = {
	[InstantModeModifier.Meta]: ['Meta', undefined],
	[InstantModeModifier.MetaLeft]: ['Meta', 'Left'],
	[InstantModeModifier.MetaRight]: ['Meta', 'Right'],
	[InstantModeModifier.Shift]: ['Shift', undefined],
	[InstantModeModifier.ShiftLeft]: ['Shift', 'Left'],
	[InstantModeModifier.ShiftRight]: ['Shift', 'Right'],
	[InstantModeModifier.Alt]: ['Alt', undefined],
	[InstantModeModifier.AltLeft]: ['Alt', 'Left'],
	[InstantModeModifier.AltRight]: ['Alt', 'Right'],
	[InstantModeModifier.Control]: ['Control', undefined],
	[InstantModeModifier.ControlLeft]: ['Control', 'Left'],
	[InstantModeModifier.ControlRight]: ['Control', 'Right'],
};

/**
 * The keys Settings offers for Instant Mode, in the order macOS lists modifiers, each as
 * its right side, its left side, then either side.
 */
export const INSTANT_MODE_MODIFIERS = [
	InstantModeModifier.MetaRight,
	InstantModeModifier.MetaLeft,
	InstantModeModifier.Meta,
	InstantModeModifier.ShiftRight,
	InstantModeModifier.ShiftLeft,
	InstantModeModifier.Shift,
	InstantModeModifier.AltRight,
	InstantModeModifier.AltLeft,
	InstantModeModifier.Alt,
	InstantModeModifier.ControlRight,
	InstantModeModifier.ControlLeft,
	InstantModeModifier.Control,
] as const;

/** As `InstantModeModifier::default` in Rust: Right Command on macOS, Right Ctrl elsewhere. */
export function defaultInstantModeModifier(platform: DesktopPlatform = desktopPlatform): InstantModeModifier {
	return platform === 'macos' ? InstantModeModifier.MetaRight : InstantModeModifier.ControlRight;
}

/** The KeyboardEvent.code of each key that counts as this modifier: one side, or both. */
export function instantModeModifierCodes(modifier: InstantModeModifier): string[] {
	const [family, side] = parts[modifier];
	return side ? [family + side] : [family + 'Left', family + 'Right'];
}

/** The modifier's keycap name on this platform, such as Command or Ctrl, without a side. */
export function modifierFamilyName(family: ModifierFamily, platform: DesktopPlatform = desktopPlatform): string {
	const mac = platform === 'macos';
	switch (family) {
		case 'Meta':
			return mac ? 'Command' : platform === 'windows' ? 'Windows' : 'Super';
		case 'Shift':
			return 'Shift';
		case 'Alt':
			return mac ? 'Option' : 'Alt';
		case 'Control':
			return mac ? 'Control' : 'Ctrl';
	}
}

/** The Instant Mode key as its keycap names it on this platform, such as Right Command or Ctrl. */
export function instantModeModifierName(modifier: InstantModeModifier, platform: DesktopPlatform = desktopPlatform): string {
	const [family, side] = parts[modifier];
	const name = modifierFamilyName(family, platform);
	return side ? `${side} ${name}` : name;
}

/**
 * The name with the key's symbol before it on macOS, as in its menus, and "either side"
 * after a key that is both: "⌘ Right Command", "⌘ Command (either side)".
 */
export function instantModeModifierLabel(modifier: InstantModeModifier, platform: DesktopPlatform = desktopPlatform): string {
	const [family, side] = parts[modifier];
	const name = instantModeModifierName(modifier, platform) + (side ? '' : ' (either side)');
	if (platform !== 'macos') return name;
	const symbol = { Meta: '⌘', Shift: '⇧', Alt: '⌥', Control: '⌃' }[family];
	return `${symbol} ${name}`;
}
