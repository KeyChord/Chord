// Chords for stories, written the way a chords file writes them: `'tn' = 'Tab: New'`.
import type {
	Chord,
	ChordHint,
	ChordPackage,
	ChordReference,
	CompiledChordsFile,
	HintPanelPackage,
} from '@chord/dev.improve.chord.lib.typeshare';

const KEY_CODES: Record<string, string> = {
	'[': 'BracketLeft',
	']': 'BracketRight',
	'\\': 'Backslash',
	'/': 'Slash',
	';': 'Semicolon',
	'\'': 'Quote',
	',': 'Comma',
	'.': 'Period',
	'-': 'Minus',
	'=': 'Equal',
	'`': 'Backquote',
	' ': 'Space',
};

/** The physical keys typed for a trigger such as `t]`. */
export function keysOf(trigger: string): string[] {
	return [...trigger].map((character) => {
		if (/^[a-z]$/i.test(character)) return `Key${character.toUpperCase()}`;
		if (/^\d$/.test(character)) return `Digit${character}`;
		const code = KEY_CODES[character];
		if (!code) throw new Error(`No key code for ${JSON.stringify(character)}`);
		return code;
	});
}

/**
 * One chords file. Keys starting with `?` are hints, which name a group of chords, as in
 * `'?t' = { name = 'Tab' }`; every other key is a chord with that name.
 */
export interface ChordsFileFixture {
	name: string
	/** Where the file sits in its package: `chords/macos.toml` for global chords, or `chords/com/apple/Safari/macos.toml` for an app's. */
	path: string
	chords: Record<string, string>
}

function compile(file: ChordsFileFixture): CompiledChordsFile {
	const chords: Chord[] = [];
	const chordHints: ChordHint[] = [];
	for (const [rawTrigger, name] of Object.entries(file.chords)) {
		if (rawTrigger.startsWith('?')) {
			const rawPattern = rawTrigger.slice(1);
			chordHints.push({ rawPattern, pattern: { keys: keysOf(rawPattern) }, description: name });
		}
		else {
			chords.push({
				rawTrigger,
				trigger: { keys: keysOf(rawTrigger) },
				name,
				index: chords.length,
				actions: [],
				fallback: false,
			});
		}
	}
	return {
		name: file.name,
		pathslug: file.path,
		meta: {},
		handlers: [],
		executables: [],
		chords,
		chordHints,
		placeholders: [],
	};
}

const isGlobal = (file: ChordsFileFixture) => file.path === 'chords/macos.toml';

export interface PackageFixture {
	name: string
	version?: string
	files: ChordsFileFixture[]
}

/** The package as Settings sees it, in `ChordPackageManagerState`. */
export function chordPackage({ name, version, files }: PackageFixture): ChordPackage {
	const compiledChordsFiles = Object.fromEntries(files.map(file => [file.path, compile(file)]));
	const globalChords: ChordReference[] = files.filter(isGlobal).flatMap(file =>
		compiledChordsFiles[file.path]!.chords.map(chord => ({ packageName: name, chordsFilePathslug: file.path, chord })));
	return {
		name,
		version,
		chordsFiles: files.map(file => file.path),
		compiledChordsFiles,
		globalChords,
	};
}

/** The package as the Hint Panel sees it, in `HintPanelState`. */
export function hintPanelPackage(fixture: PackageFixture): HintPanelPackage {
	const { name, compiledChordsFiles, globalChords } = chordPackage(fixture);
	return {
		name,
		globalChords,
		chordsFiles: Object.fromEntries(Object.entries(compiledChordsFiles).map(([path, file]) =>
			[path, { chords: file.chords, chordHints: file.chordHints }])),
	};
}

export const safari: PackageFixture = {
	name: '@keychord/chords-com.apple.safari',
	version: '0.3.2',
	files: [{
		name: 'Safari',
		path: 'chords/com/apple/Safari/macos.toml',
		chords: {
			'?w': 'Window',
			'wn': 'Window: New',
			'wp': 'Window: Private',
			'wq': 'Window: Quit',
			'?t': 'Tab',
			'tn': 'Tab: New',
			'tq': 'Tab: Quit',
			'tp': 'Tab: Pin',
			'td': 'Tab: Duplicate',
			't]': 'Tab: Next',
			't[': 'Tab: Previous',
			't1': 'Tab 1',
			't2': 'Tab 2',
			't3': 'Tab 3',
			'?f': 'Find',
			'ff': 'Find on Page',
			'fn': 'Find Next',
			'r': 'Reload',
			'l': 'Focus Address Bar',
		},
	}],
};

export const finder: PackageFixture = {
	name: '@keychord/chords-com.apple.finder',
	version: '0.2.0',
	files: [{
		name: 'Finder',
		path: 'chords/com/apple/finder/macos.toml',
		chords: {
			'?g': 'Go',
			'gh': 'Go: Home',
			'gd': 'Go: Desktop',
			'gl': 'Go: Downloads',
			'ga': 'Go: Applications',
			'n': 'New Folder',
			'i': 'Get Info',
		},
	}],
};

export const system: PackageFixture = {
	name: '@keychord/chords-os',
	version: '0.1.4',
	files: [{
		name: 'macOS System Actions',
		path: 'chords/macos.toml',
		chords: {
			'?=o': 'macOS',
			'=oq': 'Force Quit',
			'=ol': 'Lock Screen',
			'?=ov': 'Volume',
			'=ovu': 'Volume Up',
			'=ovd': 'Volume Down',
			'=ovm': 'Volume Mute',
		},
	}],
};

export const samplePackages = [safari, finder, system];
