// A stand-in for Chord's Rust backend, so pages render in Storybook without Tauri. Every
// TauRPC procedure and Tauri plugin call arrives here through `mockIPC`. State changes are
// published as `state:<id>` events, as the real backend does, so pages update in place.
import type { Router } from '@chord/dev.improve.chord.api.taurpc';
import type { CapsActivationMode, ChordLayout, InstantModeModifier } from '@chord/dev.improve.chord.lib.typeshare';
import { emit } from '@tauri-apps/api/event';
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import { action } from 'storybook/actions';
import { type BackendStates, defaultStates } from './states.ts';

type Procedures = Router[''];
export type ProcedureName = keyof Procedures;
type Handler<K extends ProcedureName> = (...args: Parameters<Procedures[K]>) =>
	Awaited<ReturnType<Procedures[K]>> | ReturnType<Procedures[K]>;
/** Answers for TauRPC procedures, taking the procedure's arguments in order. */
export type ProcedureHandlers = { [K in ProcedureName]?: Handler<K> };

/** Changes to the default states, merged one level deep into each state. */
export type StateOverrides = {
	[K in keyof BackendStates]?: BackendStates[K] extends string ? BackendStates[K] : Partial<BackendStates[K]>
};

/** What a story sets in `parameters.backend`. */
export interface BackendParameters {
	states?: StateOverrides
	procedures?: ProcedureHandlers
}

let states = defaultStates();
let overrides: ProcedureHandlers = {};

function mergeStates(base: BackendStates, changes: StateOverrides = {}): BackendStates {
	const merged = { ...base } as Record<string, unknown>;
	for (const [id, value] of Object.entries(changes)) {
		const previous = merged[id];
		merged[id] = typeof value === 'object' && value !== null && !Array.isArray(value)
			&& typeof previous === 'object' && previous !== null
			? { ...previous, ...value }
			: value;
	}
	return merged as unknown as BackendStates;
}

/** Updates one state and tells the pages, as the backend does when a setting changes. */
export function setState<K extends keyof BackendStates>(id: K, value: BackendStates[K]) {
	states = { ...states, [id]: value };
	void emit(`state:${id}`, value);
}

function updateSettings(changes: Partial<BackendStates['settings']>) {
	setState('settings', { ...states.settings, ...changes });
	return null;
}

/** Answers that make the backend behave like the app for clicks in a story. */
const defaults: ProcedureHandlers = {
	getCurrentStates: () => JSON.stringify(states),
	getStates: ids => JSON.stringify(Object.fromEntries(ids.map(id => [id, states[id as keyof BackendStates]]))),
	getOnboardingInfo: () => ({ needsMoveToApplications: false, accessibilityPaneName: 'Privacy & Security' }),
	getAppLogs: () => [
		{ level: 'info', message: 'Chord 0.4.4 started' },
		{ level: 'info', message: 'Loaded 3 packages (34 chords)' },
		{ level: 'warn', message: 'chords-raycast: Raycast is not running' },
		{ level: 'info', message: 'Ran tn (Tab: New) in Safari in 12 ms' },
	],
	listGlobalShortcutMappings: () => [
		{ shortcut: 'Control+Option+Command+F1', bundleId: 'com.apple.Safari', hotkeyId: 'safari.reader' },
	],
	listInstalledApps: () => [
		{ bundleId: 'com.apple.Safari', name: 'Safari', iconDataUrl: null, inDock: true },
		{ bundleId: 'com.apple.finder', name: 'Finder', iconDataUrl: null, inDock: true },
		{ bundleId: 'com.apple.Notes', name: 'Notes', iconDataUrl: null, inDock: false },
	],
	listLocalChordFolders: () => [],
	listPersonalPackages: () => ({
		root: '/Users/me/.chord/packages',
		packages: [{ dirname: 'default', path: '/Users/me/.chord/packages/default', files: ['chords/macos.toml'] }],
	}),
	readPersonalChordsFile: () => 'name = "My chords"\n\n[chords]\n\'\\n\' = { name = "Notes", shell = "open -a Notes" }\n',
	checkChordsFile: () => null,
	runChordCommand: command => ({ exitCode: 0, stdout: `ran ${command}\n`, stderr: '' }),
	refreshPermissions: () => states.permissions.isAccessibilityEnabled ?? false,
	voiceOverUsesCapsLock: () => false,
	pickLocalChordFolder: () => null,

	toggleAutostart: () => {
		setState('permissions', { ...states.permissions, isAutostartEnabled: !states.permissions.isAutostartEnabled });
		return null;
	},
	toggleDockIcon: () => updateSettings({ showDockIcon: !states.settings.showDockIcon }),
	toggleMenuBarIcon: () => updateSettings({ showMenuBarIcon: !states.settings.showMenuBarIcon }),
	toggleHideHintPanelByDefault: () => updateSettings({ isChordPanelHiddenByDefault: !states.settings.isChordPanelHiddenByDefault }),
	setSettingsSidebarCollapsed: collapsed => updateSettings({ isSettingsSidebarCollapsed: collapsed }),
	setTypingSoundsEnabled: enabled => updateSettings({ typingSoundsEnabled: enabled }),
	setControlSpaceEnabled: enabled => updateSettings({ controlSpaceEnabled: enabled }),
	setBetaUpdatesEnabled: enabled => updateSettings({ betaUpdatesEnabled: enabled }),
	setOnboardingComplete: complete => updateSettings({ isOnboardingComplete: complete }),
	setActivationKeys: (leader, push) => updateSettings({ activationKeys: { leader, push } }),
	setCapsActivation: (mode, windowMs) => updateSettings({ capsActivation: { mode: mode as CapsActivationMode, windowMs } }),
	setInstantModeModifier: modifier => updateSettings({ instantModeModifier: modifier as InstantModeModifier }),
	setDefaultGlobalPrefixForPlaceholders: symbol => updateSettings({ defaultGlobalPrefixForPlaceholders: symbol }),
	setHintPanelLayout: (layout) => {
		setState('chord-panel', { ...states['chord-panel'], layout: layout as ChordLayout });
		return null;
	},
	setPackageOrder: (order) => {
		setState('chord-package-store', { order });
		return null;
	},
	setChordMacro: (target, sequence, previousTarget) => {
		const sameTarget = (other: typeof target) => other.type === target.type && other.value === target.value;
		const replaced = previousTarget ?? target;
		const entries = states['chord-macros'].entries.filter(entry =>
			!(entry.target.type === replaced.type && entry.target.value === replaced.value) && !sameTarget(entry.target));
		setState('chord-macros', { entries: [...entries, { target, sequence, persistent: true }] });
		return null;
	},
	removeChordMacro: (target) => {
		setState('chord-macros', {
			entries: states['chord-macros'].entries.filter(entry =>
				!(entry.target.type === target.type && entry.target.value === target.value)),
		});
		return null;
	},
};

const TAURPC_PREFIX = 'TauRPC__';
const logCall = action('backend');

function handle(command: string, payload: Record<string, unknown> = {}): unknown {
	if (command.startsWith(TAURPC_PREFIX)) {
		const name = command.slice(TAURPC_PREFIX.length) as ProcedureName;
		// TauRPC sends the arguments as an object in parameter order.
		const args = Object.values(payload);
		if (name !== 'getCurrentStates' && name !== 'getStates') {
			logCall(name, ...args);
		}
		const handler = (overrides[name] ?? defaults[name]) as ((...args: unknown[]) => unknown) | undefined;
		return handler ? handler(...args) : null;
	}

	// Tauri's own plugins: windows, menus, the log and the opener.
	switch (command) {
		case 'plugin:window|theme':
			return document.documentElement.classList.contains('dark') ? 'dark' : 'light';
		case 'plugin:menu|new':
			return [1, String(payload.options && (payload.options as { id?: string }).id || 'menu')];
		case 'plugin:opener|open_url':
			logCall('openUrl', payload.url);
			return null;
		default:
			return null;
	}
}

let installed = false;

/** Replaces the backend's state and answers for the next story. */
export function loadBackend({ states: stateOverrides, procedures }: BackendParameters = {}) {
	if (!installed) {
		installed = true;
		mockWindows('settings');
		mockIPC((command, payload) => handle(command, payload as Record<string, unknown> | undefined), { shouldMockEvents: true });
	}
	states = mergeStates(defaultStates(), stateOverrides);
	overrides = procedures ?? {};
}

export function currentStates() {
	return states;
}
