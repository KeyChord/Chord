import getPrettyKey from 'pretty-key';

export function normalizeToken(token: string) {
	const pretty = getPrettyKey(token);
	const normalized = pretty === '_' ? '-' : pretty;
	return normalized.length === 1 ? normalized.toUpperCase() : normalized;
}

/** Typed escapes stay as typed; only Tab replaces them, natively. */
export function normalizeChordTokens(keys: string[]) {
	return keys.map(normalizeToken);
}

const ENTER = normalizeToken('Enter');

/** Insert-mode text starts at an adjacent `''` pair or at the final, open `'`. */
export function quoteTextPositions(tokens: readonly (string | readonly string[])[], quoteCount: number, inserting: boolean) {
	const positions: number[] = [];
	for (let index = 0; index < tokens.length && positions.length < quoteCount; index++) {
		if (tokens[index] !== "'") continue;
		if (tokens[index + 1] === "'") {
			positions.push(index);
			index++;
		} else if (inserting && index === tokens.length - 1) {
			positions.push(index);
		}
	}
	return positions;
}

export function withQuoteTexts<T extends string | readonly string[]>(tokens: T[], quotes: string[], inserting: boolean) {
	const positions = quoteTextPositions(tokens, quotes.length, inserting);
	const result: (T | string)[] = [];
	let quote = 0;
	for (const [index, token] of tokens.entries()) {
		result.push(token);
		if (index === positions[quote]) {
			result.push(quotes[quote++]!);
		}
	}
	return result;
}

/** Where each block of `tokens` ends among the display tokens of `withQuoteTexts`. */
export function blockDisplayEnds(tokens: string[], quotes: string[], blocks: number[]) {
	return blocks.map(end => withQuoteTexts(tokens.slice(0, end), quotes, false).length);
}

/** Whether `next` only drops keys or quote text from the end of `previous`, as Backspace does. */
export function isDeletionOf(next: string[], previous: string[]) {
	const nextText = next.join('\0');
	const previousText = previous.join('\0');
	return nextText.length < previousText.length && previousText.startsWith(nextText);
}

export interface CommandPrefix {
	/** Digits of a leading repeat count, after its `0` (`012ab` has `1`, `2`). */
	count: string[];
	/** Options inside a closed `config` block, or null when there is none. */
	config: string[] | null;
	/** Everything before the chord being typed: count, config and earlier chords. */
	tokens: string[];
	/** Zero-based position of the step being typed in an Enter-separated sequence. */
	chordIndex: number;
}

/** Mirrors the native command parser: Enter separates steps after a count or config block. */
export function getCommandPrefix(tokens: string[]): CommandPrefix {
	// `0` starts a repeat count when a digit from 1 to 9 follows, else a Chord command.
	const countLength = getCountLength(tokens);
	if (tokens[0] === '0' && countLength === 0) return { count: [], config: null, tokens: [], chordIndex: 0 };
	const count = tokens.slice(1, countLength);
	let start = countLength;
	let config: string[] | null = null;
	if (tokens[start] === '`') {
		const end = tokens.indexOf('`', start + 1);
		if (end === -1) return { count, config, tokens: tokens.slice(0, countLength), chordIndex: 0 };
		config = tokens.slice(start + 1, end);
		start = end + 1;
	}
	let chordIndex = 0;
	while (count.length > 0 || config) {
		let end = start;
		if (tokens[end] === "'") {
			// A quote, which may contain Enter, then its optional config block.
			end = tokens.indexOf("'", end + 1);
			if (end === -1) break;
			end++;
			if (tokens[end] === '`') {
				end = tokens.indexOf('`', end + 1);
				if (end === -1) break;
				end++;
			}
			if (tokens[end] !== ENTER) break;
		} else {
			end = tokens.indexOf(ENTER, end);
			if (end === -1) break;
		}
		start = end + 1;
		chordIndex++;
	}
	return { count, config, tokens: tokens.slice(0, start), chordIndex };
}

/** Keys of a leading `0<count>`, or 0 when the input has no repeat count. */
export function getCountLength(tokens: string[]) {
	if (tokens[0] !== '0' || !/^[1-9]$/.test(tokens[1] ?? '')) return 0;
	const end = tokens.findIndex((token, index) => index > 1 && !/^\d$/.test(token));
	return end === -1 ? tokens.length : end;
}

export function getCommandLabel(prefix: CommandPrefix) {
	const parts: string[] = [];
	if (prefix.count.length > 0) {
		const count = Number(prefix.count.join(''));
		parts.push(count === 1 ? 'Loop' : `Repeat ${count} times`);
	}
	if (prefix.config) parts.push(`\`${prefix.config.join('').toLowerCase()}\``);
	if (prefix.chordIndex > 0) parts.push(`Step ${prefix.chordIndex + 1}`);
	return parts.join(' · ');
}

export function getRangeHint(hint: { prefix: string[], keys: string[], description: string, isRepeatCount: boolean }, commandPrefix: CommandPrefix) {
	const prefixTokens = commandPrefix.tokens;
	const countLength = commandPrefix.count.length > 0 ? commandPrefix.count.length + 1 : 0;
	// Digits after a config block or separator start a chord, not a count.
	if (hint.isRepeatCount && prefixTokens.length > countLength) return null;
	// A started count continues with any digit; its `0` is already typed.
	const continuesCount = hint.isRepeatCount && countLength > 0;
	const keys = continuesCount
		? ['0', ...hint.keys.filter(key => key !== '0')]
		: hint.keys;
	return {
		prefix: continuesCount ? prefixTokens : [...prefixTokens, ...hint.prefix],
		keys,
		label: keys.length === 1 ? keys[0]! : `${keys[0]}-${keys.at(-1)}`,
		description: hint.description,
	};
}
