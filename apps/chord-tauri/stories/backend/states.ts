// What Chord's backend reports on a Mac that has finished setup and installed a few packages.
import type { TauriStates } from '@chord/dev.improve.chord.lib.state';
import {
	AppModeState,
	CapsActivationMode,
	ChordLayout,
	type HintPanelState,
	InstantModeModifier,
} from '@chord/dev.improve.chord.lib.typeshare';
import { chordPackage, hintPanelPackage, samplePackages } from './chords.ts';

/** Every state the backend publishes, including the Hint Panel's own. */
export interface BackendStates extends TauriStates {
	'hint-panel': HintPanelState
}

export function defaultStates(): BackendStates {
	return {
		'app-mode': AppModeState.Idle,
		'app-update': { status: 'idle' },
		'keyboard': { isCapsPressed: false, isShiftPressed: false },
		'chord-panel': { isVisible: true, layout: ChordLayout.SidebarLeft },
		'chord-input': { input: [], quotes: [], inserting: false, blocks: [], openBlock: false },
		'chord-execution': { loops: [], metaCommands: [], haltLoopTemplate: '0h{id}' },
		'chord-macros': {
			entries: [
				{ target: { type: 'named', value: 'email' }, sequence: '\'me@example.com\'', persistent: true },
				{ target: { type: 'buffer', value: 1 }, sequence: 'tn', persistent: false },
			],
		},
		'settings': {
			bundleIdsNeedingRelaunch: [],
			cliCommand: 'chord',
			isCliInstalled: true,
			showMenuBarIcon: true,
			showDockIcon: false,
			isChordPanelHiddenByDefault: false,
			typingSoundsEnabled: false,
			controlSpaceEnabled: false,
			isOnboardingComplete: true,
			isSettingsSidebarCollapsed: false,
			defaultGlobalPrefixForPlaceholders: ';',
			activationKeys: { leader: 'CapsLock', push: 'Space' },
			capsActivation: { mode: CapsActivationMode.Automatic, windowMs: 300 },
			instantModeModifier: InstantModeModifier.Meta,
			betaUpdatesEnabled: false,
		},
		'permissions': { isAutostartEnabled: true, isAccessibilityEnabled: true },
		'git-repos': {
			repos: Object.fromEntries(samplePackages.map(({ name }) => {
				const repoName = name.replace('@keychord/', '');
				const slug = `keychord/${repoName}`;
				return [slug, {
					owner: 'keychord',
					name: repoName,
					slug,
					url: `https://github.com/${slug}`,
					localAbspath: `/Users/me/.chord/packages/.sources/github.com/${slug}`,
					headShortSha: '24da767',
				}];
			})),
			updateCheck: { checking: false, checkedAt: Date.UTC(2026, 11, 15, 9), failed: [] },
		},
		'frontmost': { frontmostAppBundleId: 'com.apple.Safari', filePickerActive: false },
		'chord-package-manager': {
			packages: samplePackages.map(chordPackage),
			builtinPackages: samplePackages.map(({ name }) => name),
			errors: {},
			personalPackages: [{ dirname: 'default', name: 'default' }],
			thirdPartyPackages: [],
			packageRepos: Object.fromEntries(samplePackages.map(({ name }) => [name, `keychord/${name.replace('@keychord/', '')}`])),
		},
		'desktop-app-manager': {
			appsNeedingRelaunch: [],
			appsMetadata: {
				'com.apple.Safari': { bundleId: 'com.apple.Safari', displayName: 'Safari' },
				'com.apple.finder': { bundleId: 'com.apple.finder', displayName: 'Finder' },
			},
		},
		'chord-package-store': { order: samplePackages.map(({ name }) => name) },
		'hint-panel': { packages: samplePackages.map(hintPanelPackage) },
	};
}
