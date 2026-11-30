import { InstantModeModifier } from '@chord/dev.improve.chord.lib.typeshare';
import { expect, test } from 'bun:test';
import { defaultInstantModeModifier, INSTANT_MODE_MODIFIERS, instantModeModifierLabel, instantModeModifierName } from '#instant-mode-modifier';

test('every Instant Mode key is offered once and named for its platform', () => {
	expect(new Set(INSTANT_MODE_MODIFIERS).size).toBe(Object.values(InstantModeModifier).length);
	expect(instantModeModifierLabel(InstantModeModifier.Meta, 'macos')).toBe('⌘ Command');
	expect(instantModeModifierLabel(InstantModeModifier.Alt, 'macos')).toBe('⌥ Option');
	expect(instantModeModifierLabel(InstantModeModifier.Control, 'windows')).toBe('Ctrl');
	expect(instantModeModifierName(InstantModeModifier.Meta, 'windows')).toBe('Windows');
	expect(instantModeModifierName(InstantModeModifier.Meta, 'linux')).toBe('Super');
	expect(instantModeModifierName(InstantModeModifier.Shift, 'linux')).toBe('Shift');
	expect(defaultInstantModeModifier('macos')).toBe(InstantModeModifier.Meta);
	expect(defaultInstantModeModifier('windows')).toBe(InstantModeModifier.Control);
});
