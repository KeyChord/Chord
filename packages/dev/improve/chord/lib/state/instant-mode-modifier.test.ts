import { InstantModeModifier } from '@chord/dev.improve.chord.lib.typeshare';
import { expect, test } from 'bun:test';
import { defaultInstantModeModifier, INSTANT_MODE_MODIFIERS, instantModeModifierCodes, instantModeModifierLabel, instantModeModifierName } from '#instant-mode-modifier';

test('every Instant Mode key is offered once and named for its platform', () => {
	expect(new Set(INSTANT_MODE_MODIFIERS).size).toBe(Object.values(InstantModeModifier).length);
	expect(instantModeModifierLabel(InstantModeModifier.MetaRight, 'macos')).toBe('⌘ Right Command');
	expect(instantModeModifierLabel(InstantModeModifier.Meta, 'macos')).toBe('⌘ Command (either side)');
	expect(instantModeModifierLabel(InstantModeModifier.AltLeft, 'macos')).toBe('⌥ Left Option');
	expect(instantModeModifierLabel(InstantModeModifier.Control, 'windows')).toBe('Ctrl (either side)');
	expect(instantModeModifierLabel(InstantModeModifier.ControlRight, 'windows')).toBe('Right Ctrl');
	expect(instantModeModifierName(InstantModeModifier.Meta, 'windows')).toBe('Windows');
	expect(instantModeModifierName(InstantModeModifier.MetaRight, 'macos')).toBe('Right Command');
	expect(instantModeModifierName(InstantModeModifier.Meta, 'linux')).toBe('Super');
	expect(instantModeModifierName(InstantModeModifier.Shift, 'linux')).toBe('Shift');
});

test('the default is the right side, leaving the left side to ordinary shortcuts', () => {
	expect(defaultInstantModeModifier('macos')).toBe(InstantModeModifier.MetaRight);
	expect(defaultInstantModeModifier('windows')).toBe(InstantModeModifier.ControlRight);
	expect(instantModeModifierCodes(InstantModeModifier.MetaRight)).toEqual(['MetaRight']);
	expect(instantModeModifierCodes(InstantModeModifier.Shift)).toEqual(['ShiftLeft', 'ShiftRight']);
});
