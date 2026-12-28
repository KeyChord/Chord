import type { Chord } from '@chord/dev.improve.chord.lib.typeshare';
import { normalizeChordTokens } from '#chord-tokens';

export interface KeyRow {
	token: string
	keys: string[]
	description: string
}

export type KeyColumn = {
	index: number
	rows: KeyRow[]
} & ({
	selectedToken: string
	/** The typed key, or every key of a run of free text grouped into one keycap. */
	selectedLabel: string | string[]
} | {
	selectedToken?: undefined
	selectedLabel?: undefined
});

export interface HintSequence {
	tokens: string[]
	description: string
}

export interface RangeHint {
	prefix: string[]
	keys: string[]
	label: string
	description: string
}

/**
 * Each loaded chord's keys as the panel shows them. Every keystroke draws from all active
 * chords, while the chords themselves change only when packages reload, which replaces them.
 */
const chordTokens = new WeakMap<Chord, readonly string[]>();

function tokensOf(chord: Chord): readonly string[] {
	let tokens = chordTokens.get(chord);
	if (!tokens) {
		tokens = 'keys' in chord.trigger ? normalizeChordTokens(chord.trigger.keys) : [];
		chordTokens.set(chord, tokens);
	}
	return tokens;
}

const isLetter = (token: string) => /^[A-Z]$/.test(token);

/** Single letters from A to Z in every locale, then the other tokens. */
function sortTokens(tokens: string[]) {
	return [
		...tokens.filter(isLetter).sort(),
		...tokens.filter(token => !isLetter(token)).sort((left, right) => left.localeCompare(right)),
	];
}

/** The keys to offer at each position of the typed sequence, one column per position. */
export function getKeyColumns({
	activeChords,
	hintSequences,
	hintDescription,
	rangeHints,
	selectedTokens,
	commandPrefixTokens,
	columnCount,
	defaultPlaceholderToken,
	quoteKeys,
	groupFreeTextFrom,
}: {
	/** In priority order: the first chord with a sequence names it. */
	activeChords: Chord[]
	hintSequences: HintSequence[]
	/** The description of a hint written with this raw key sequence, in lowercase. */
	hintDescription: (sequence: string) => string | undefined
	rangeHints: RangeHint[]
	selectedTokens: string[]
	commandPrefixTokens: string[]
	columnCount: number
	defaultPlaceholderToken: string | undefined
	/** Positions of quote marks, which free text never swallows. */
	quoteKeys: ReadonlySet<number>
	/** Where unmatched keys start grouping into one keycap, or undefined to keep them apart. */
	groupFreeTextFrom: number | undefined
}): KeyColumn[] {
	const prefixLength = commandPrefixTokens.length;
	const tokenAt = (tokens: readonly string[], index: number) =>
		index < prefixLength ? commandPrefixTokens[index] : tokens[index - prefixLength];

	// What still matches every key typed before the column being drawn. Each column only
	// narrows these, so a long sequence costs no more than its first column.
	let chords = activeChords.flatMap(chord => {
		const tokens = tokensOf(chord);
		return tokens.length > 0 ? [{ chord, tokens }] : [];
	});
	let hints = hintSequences;
	let ranges = rangeHints;

	const columns: KeyColumn[] = [];
	for (let columnIndex = 0; columnIndex < columnCount;) {
		const selectedToken = selectedTokens[columnIndex];
		const activeTokens = new Set<string>();
		const exactChords = new Map<string, Chord>();
		for (const { chord, tokens } of chords) {
			const token = tokenAt(tokens, columnIndex);
			if (!token) continue;
			activeTokens.add(token);
			if (prefixLength + tokens.length === columnIndex + 1 && !exactChords.has(token)) {
				exactChords.set(token, chord);
			}
		}
		// Explicit hints are options even when their handler uses a regex trigger.
		const exactHints = new Map<string, HintSequence>();
		for (const hint of hints) {
			const token = hint.tokens[columnIndex];
			if (!token) continue;
			activeTokens.add(token);
			// The last hint for a sequence wins.
			if (hint.tokens.length === columnIndex + 1) exactHints.set(token, hint);
		}
		const matchingRanges = ranges.filter(hint => hint.prefix.length === columnIndex);

		const unmatchedToken = selectedToken && !activeTokens.has(selectedToken)
			&& !matchingRanges.some(range => range.keys.includes(selectedToken))
			? selectedToken
			: undefined;
		let nextColumnIndex = columnIndex + 1;
		// Once a key has no matching continuation, group the following keys up to any insert-mode quote.
		if (groupFreeTextFrom !== undefined && columnIndex >= groupFreeTextFrom && unmatchedToken && !quoteKeys.has(columnIndex)) {
			while (nextColumnIndex < selectedTokens.length && !quoteKeys.has(nextColumnIndex)) nextColumnIndex++;
		}
		if (selectedToken) activeTokens.add(selectedToken);
		for (const range of matchingRanges) {
			for (const token of range.keys) activeTokens.delete(token);
		}

		const typed = selectedTokens.slice(0, columnIndex).join('');
		const rows = new Map<string, KeyRow>();
		for (const token of activeTokens) {
			const exactChord = exactChords.get(token);
			const isDefaultPlaceholderPrefix = columnIndex === prefixLength && token === defaultPlaceholderToken;
			const description = exactHints.get(token)?.description
				?? hintDescription((typed + token).toLowerCase())
				?? exactChord?.name;
			rows.set(token, {
				token,
				keys: [token],
				description: description || (isDefaultPlaceholderPrefix ? exactChord?.name || 'More' : ''),
			});
		}
		for (const range of matchingRanges) {
			// Later range hints take precedence when they use the same label.
			rows.set(range.label, { token: range.label, keys: range.keys, description: range.description });
		}

		const order = sortTokens([...rows.keys()].filter(token => token !== unmatchedToken));
		if (unmatchedToken) order.unshift(unmatchedToken);
		columns.push({
			index: columnIndex,
			rows: order.map(token => rows.get(token)!),
			...(selectedToken && {
				selectedToken,
				selectedLabel: nextColumnIndex === columnIndex + 1
					? selectedToken
					: selectedTokens.slice(columnIndex, nextColumnIndex),
			}),
		} as KeyColumn);

		for (; columnIndex < nextColumnIndex; columnIndex++) {
			const token = selectedTokens[columnIndex];
			const index = columnIndex;
			chords = chords.filter(({ tokens }) => tokenAt(tokens, index) === token);
			hints = hints.filter(hint => hint.tokens[index] === token);
			ranges = ranges.filter(hint => hint.prefix[index] === token);
		}
	}
	return columns;
}
