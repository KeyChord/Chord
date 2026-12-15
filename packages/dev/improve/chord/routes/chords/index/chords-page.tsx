import type { AppSettingsState, Chord, ChordExecutionState, ChordHint, ChordInputState, ChordMacrosState, ChordPanelState, ChordReference, FrontmostState, HintPanelState, InstantModeModifier } from '@chord/dev.improve.chord.lib.typeshare';
import { cn } from '@chord/com.npmjs.utils-cn';
import { ActivationKeyLabel, hasKeySymbol, Kbd, KeyLabel } from '@chord/dev.improve.chord.components.ui.kbd';
import { activationKeyName, activationKeysLabel, availableInstantModeKey, DEFAULT_ACTIVATION_KEYS, type ActivationKeys } from '@chord/dev.improve.chord.lib.state/activation-keys';
import { useHintPanelState } from '@chord/dev.improve.chord.lib.state/hint-panel';
import { getCollapseEarlierKeys, getPanelDensity, subscribePanelPreferences } from '@chord/dev.improve.chord.lib.state/panel-preferences';
import { defaultInstantModeModifier } from '@chord/dev.improve.chord.lib.state/instant-mode-modifier';
import { emit, listen } from '@tauri-apps/api/event';
import { blockDisplayEnds, getCommandPrefix, getRangeHint, isDeletionOf, normalizeChordTokens, normalizeToken, quoteTextPositions, withQuoteTexts } from '#chord-tokens';
import { getEscapeSuggestions } from '#chord-suggestions';
import { type ReactNode, useCallback, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from 'react';

const LETTER_TOKENS = Array.from({ length: 26 }, (_, index) =>
	String.fromCharCode('A'.charCodeAt(0) + index));
const MAX_KEY_SIZE = 32;
/** Compact rows keep one size: the sidebar's room comes from leaving out the space between them. */
const COMPACT_KEY_SIZE = 22;
const COMPACT_ROW_GAP = 2;
const COMPACT_DESCRIPTION_FONT_SIZE = 13;
/** The sidebar card's corner radius, as its rounded-right class has it. */
const NATIVE_SURFACE_RADIUS = { cozy: 32, compact: 20 } as const;
/** The widest the sidebar card gets, as `INDICATOR_WIDTH` in `chord_mode_panel.rs`. */
const SIDEBAR_MAX_WIDTH = 640;
// How far each card's box-shadow reaches past its edge: offset plus radius. Chord sizes
// the panel's window to the card and that reach, since WebKit keeps pixels for the
// whole window, transparent or not. (Tailwind reads comments, so no class names here.)
const SIDEBAR_SHADOW_REACH = 18 + 60; // the sidebar card's x offset plus radius, to the right
const FLOATING_SHADOW_REACH = 12 - 4; // the floating card's radius less y offset, above
const SHOW_DEVELOPMENT_LABEL = import.meta.env.DEV;
/** Columns the sidebar shows in full; earlier keys fold into a trail beside them. */
const MAX_FULL_COLUMNS = 3;
const MAX_TRAIL_KEYS = 3;
const SINGLE_LETTER_TOKEN_REGEX = /^[A-Z]$/;
const MAX_ESCAPE_SUGGESTIONS = 10;

function ChordEscapeSuggestions({ result, canExpand }: {
	result: NonNullable<ReturnType<typeof getEscapeSuggestions>>
	canExpand: boolean
}) {
	const visible = result.suggestions.slice(0, MAX_ESCAPE_SUGGESTIONS);
	return (
		<div className="w-full min-w-72 max-w-lg border-t border-foreground/10 pt-3 text-left" aria-live="polite">
			<p className="mb-2 text-xs font-medium text-foreground/60">Suggestions{canExpand && result.active && ' · Tab inserts the highlighted one'}</p>
			{visible.length > 0 ? <ul aria-label="Escape suggestions" className="space-y-2">
				{visible.map(suggestion => {
					const isActive = canExpand && suggestion.reference === result.active;
					return <li key={suggestion.reference} aria-current={isActive || undefined} className="flex min-w-0 items-baseline gap-3 text-sm">
						<code className={cn('max-w-64 shrink-0 truncate rounded-md border px-2 py-0.5', isActive ? 'border-foreground/60 bg-background font-semibold' : 'border-border/70 bg-background/80')} title={suggestion.reference}>{suggestion.reference}</code>
						<span className={cn('min-w-0 truncate text-foreground/75', suggestion.kind === 'macro' && 'font-mono')} title={suggestion.description}>{suggestion.description}</span>
						{isActive && <Kbd className="ml-auto shrink-0 rounded border border-border/80 px-1 text-[10px] text-foreground/70">Tab</Kbd>}
					</li>;
				})}
			</ul> : <p className="text-sm text-foreground/60">No matching macros or special keys.</p>}
			{result.suggestions.length > visible.length && <p className="mt-2 text-xs text-foreground/60">{result.suggestions.length - visible.length} more · Keep typing to narrow the list</p>}
		</div>
	);
}

/** The open quote's text with a caret; whitespace stays visible. */
function InsertText({ text }: { text: string }) {
	return (
		<span className="whitespace-pre-wrap break-all">
			{text}
			<span aria-hidden className="ml-px inline-block h-[1em] w-px translate-y-[0.15em] animate-pulse bg-current" />
		</span>
	);
}

function clamp(value: number, min: number, max: number) {
	return Math.min(Math.max(value, min), max);
}

function sortTokens(tokens: Iterable<string>) {
	const tokenSet = new Set(tokens);
	const letterTokens = LETTER_TOKENS.filter(token => tokenSet.has(token));
	const otherTokens = [...tokenSet]
		.filter(token => !SINGLE_LETTER_TOKEN_REGEX.test(token))
		.sort((left, right) => left.localeCompare(right));

	return [...letterTokens, ...otherTokens];
}

/** Retained keys: a locked global prefix, or a local block typed with Shift held. */
type BlockState = 'solid' | 'open';

/** Class names for a key in a block; an open block is still being typed with Shift held. */
function blockKeyClassName(block: BlockState) {
	return cn('border-sky-400/90 bg-sky-100 text-sky-950 dark:border-sky-400/70 dark:bg-sky-500/30 dark:text-sky-50', block === 'open' && 'border-dashed bg-sky-50 dark:bg-sky-500/15');
}

function ChordKeyLabel({ label }: { label: string | string[] }) {
	if (typeof label === 'string') return <KeyLabel label={label} />;
	if (!label.some(hasKeySymbol)) return label.join('');
	return <span>{label.map((key, index) => <KeyLabel key={index} label={key} />)}</span>;
}

function ChordKeyRow({
	token,
	description = '',
	error,
	isSelected = false,
	isFailed = false,
	isDimmed = false,
	block,
	keySize,
	descriptionFontSize,
	compact = false,
}: {
	token: string | string[]
	description?: string
	/** Shown in place of the description. */
	error?: string
	isSelected?: boolean
	/** Selected keys belong to input that failed to execute. */
	isFailed?: boolean
	isDimmed?: boolean
	/** The selected key belongs to a block. */
	block?: BlockState
	keySize: number
	descriptionFontSize: number
	compact?: boolean
}) {
	return (
		<div
			className={cn(
				'flex max-w-full min-w-0 shrink-0 items-center',
				compact ? 'gap-2' : 'gap-3',
				isDimmed ? 'opacity-35' : 'opacity-100',
				'text-foreground/95',
			)}
		>
			<Kbd
				style={{
					height: `${keySize}px`,
					minWidth: `${keySize}px`,
					fontSize: `${Math.max(12, Math.round(keySize * 0.48))}px`,
				}}
				className={cn(
					'max-w-full shrink-0 overflow-hidden rounded-md border shadow-[inset_0_1px_0_rgba(255,255,255,0.35),0_1px_2px_rgba(0,0,0,0.18)] dark:shadow-[inset_0_1px_0_rgba(255,255,255,0.05),0_1px_2px_rgba(0,0,0,0.18)]',
					token.length > 1 ? 'px-2' : 'px-0',
					isSelected
						? block
							? blockKeyClassName(block)
							: isFailed
								? 'border-red-400/90 bg-red-100 text-red-950 dark:border-red-400/70 dark:bg-red-500/30 dark:text-red-50 shadow-[inset_0_1px_0_rgba(255,255,255,0.5),0_0_0_1px_rgba(248,113,113,0.35),0_4px_10px_rgba(239,68,68,0.25)] dark:shadow-[0_1px_2px_rgba(0,0,0,0.18)]'
								: 'border-emerald-400/90 bg-emerald-100 text-emerald-950 dark:border-emerald-400/70 dark:bg-emerald-500/30 dark:text-emerald-50 shadow-[inset_0_1px_0_rgba(255,255,255,0.5),0_0_0_1px_rgba(52,211,153,0.35),0_4px_10px_rgba(16,185,129,0.25)] dark:shadow-[0_1px_2px_rgba(0,0,0,0.18)]'
						: 'border-border/80 bg-background/95 text-foreground',
				)}
			>
				<ChordKeyLabel label={token} />
			</Kbd>
			{error
				? <div role="alert" className="line-clamp-2 min-w-0 max-w-80 wrap-anywhere text-red-600 dark:text-red-400" style={{ fontSize: `${descriptionFontSize}px` }}>{error}</div>
				: <div className="min-w-0 wrap-anywhere" style={{ fontSize: `${descriptionFontSize}px` }}>{description}</div>}
		</div>
	);
}

export function ChordsPage() {
	return (
		<HintPanelStates>
			{(chordInputData, chordPanelData, frontmostData, hintPanelData, chordExecutionData, chordMacrosData, settings) => (
				<ChordsPageContent chordInputData={chordInputData} chordPanelData={chordPanelData} frontmostData={frontmostData} hintPanelData={hintPanelData} chordExecutionData={chordExecutionData} chordMacrosData={chordMacrosData} defaultGlobalPrefixForPlaceholders={settings.defaultGlobalPrefixForPlaceholders} instantModeModifier={settings.instantModeModifier} activationKeys={settings.activationKeys} />
			)}
		</HintPanelStates>
	);
}

/**
 * Renders once every state the panel draws from has loaded. The panel takes no clicks, so
 * unlike `StateQueries` it offers no retry; leaving it out also keeps HeroUI's button, and
 * the libraries it brings, out of the panel's page.
 */
function HintPanelStates({ children }: {
	children: (
		chordInput: ChordInputState,
		chordPanel: ChordPanelState,
		frontmost: FrontmostState,
		hintPanel: HintPanelState,
		chordExecution: ChordExecutionState,
		chordMacros: ChordMacrosState,
		settings: AppSettingsState,
	) => ReactNode
}) {
	const queries = [
		useHintPanelState('chord-input'),
		useHintPanelState('chord-panel'),
		useHintPanelState('frontmost'),
		useHintPanelState('hint-panel'),
		useHintPanelState('chord-execution'),
		useHintPanelState('chord-macros'),
		useHintPanelState('settings'),
	] as const;
	if (queries.some(query => query.isError && query.data === undefined)) {
		return <div role="alert" className="p-4 text-sm text-muted-foreground">Could not load app state.</div>;
	}
	const [chordInput, chordPanel, frontmost, hintPanel, chordExecution, chordMacros, settings] = queries;
	if (!chordInput.data || !chordPanel.data || !frontmost.data || !hintPanel.data || !chordExecution.data || !chordMacros.data || !settings.data) {
		return null;
	}
	return children(chordInput.data, chordPanel.data, frontmost.data, hintPanel.data, chordExecution.data, chordMacros.data, settings.data);
}

export function ChordsPageContent({
	chordInputData,
	chordPanelData,
	frontmostData,
	hintPanelData,
	chordExecutionData,
	chordMacrosData,
	defaultGlobalPrefixForPlaceholders,
	instantModeModifier,
	activationKeys = DEFAULT_ACTIVATION_KEYS,
}: {
	chordInputData: ChordInputState
	chordPanelData: ChordPanelState
	frontmostData: FrontmostState
	hintPanelData: HintPanelState
	chordExecutionData: ChordExecutionState
	chordMacrosData: ChordMacrosState
	defaultGlobalPrefixForPlaceholders?: string
	activationKeys?: ActivationKeys
	/** The key held for Instant Mode, as chosen in Settings. */
	instantModeModifier?: InstantModeModifier
}) {
	const chordInputState = chordInputData;
	const chordPanelState = chordPanelData;
	const { overlayAppBundleId } = frontmostData;
	const frontmostAppBundleId = overlayAppBundleId ?? frontmostData.frontmostAppBundleId;
	const filePickerActive = !overlayAppBundleId && frontmostData.filePickerActive;
	const { packages } = hintPanelData;
	const { loops, metaCommands, haltLoopTemplate } = chordExecutionData;
	const isFloating = chordPanelState.layout === 'floating-bottom';
	const instantKeyName = availableInstantModeKey(instantModeModifier ?? defaultInstantModeModifier(), activationKeys);
	const pushKeyName = activationKeyName(activationKeys.push);
	const density = useSyncExternalStore(subscribePanelPreferences, getPanelDensity, getPanelDensity);
	const compact = density === 'compact';

	const [viewportHeight, setViewportHeight] = useState(() => window.innerHeight);
	const [surfaceVersion, setSurfaceVersion] = useState(0);
	const surfaceRef = useRef<HTMLDivElement>(null);
	const floatingBarRef = useRef<HTMLDivElement>(null);
	const floatingKeysRef = useRef<HTMLDivElement>(null);
	/** The widest the floating bar has been while the current buffer was typed. */
	const floatingWidthFloorRef = useRef<{ tokens: string[], width: number } | null>(null);
	const reportedExtentRef = useRef('');

	const emitSurfaceRect = useCallback(() => {
		const surface = surfaceRef.current;
		const bar = floatingBarRef.current;
		if (!surface || !bar) {
			return;
		}

		// The window the card needs: the sidebar card's width from the left edge, and the
		// floating card's height from the bottom, each with its box-shadow's reach. Layout
		// boxes ignore the transforms that slide the card out of view, so a hidden card
		// keeps its room.
		const extent = JSON.stringify({
			layout: chordPanelState.layout,
			width: Math.ceil(bar.offsetLeft + bar.offsetWidth + SIDEBAR_SHADOW_REACH),
			height: Math.ceil(window.innerHeight - bar.offsetTop + FLOATING_SHADOW_REACH),
		});
		if (extent !== reportedExtentRef.current) {
			reportedExtentRef.current = extent;
			void emit('chorder-panel-extent', JSON.parse(extent));
		}

		const rect = surface.getBoundingClientRect();
		void emit('chorder-surface-rect', {
			x: rect.left,
			y: window.innerHeight - rect.bottom,
			width: rect.width,
			height: rect.height,
			radius: isFloating ? 16 : NATIVE_SURFACE_RADIUS[density],
			flushLeft: !isFloating,
		});
	}, [isFloating, chordPanelState.layout, density]);

	useEffect(() => {
		const handleResize = () => {
			setViewportHeight(window.innerHeight);
		};

		window.addEventListener('resize', handleResize);
		return () => {
			window.removeEventListener('resize', handleResize);
		};
	}, []);

	useEffect(() => {
		const unlistenPromise = listen('chorder-will-show', () => {
			setSurfaceVersion(version => version + 1);
		});

		return () => {
			void unlistenPromise.then(unlisten => unlisten?.());
		};
	}, []);

	useEffect(() => {
		void emit('chorder-window-ready');
	}, []);

	useLayoutEffect(() => {
		if (surfaceVersion === 0) {
			return;
		}

		emitSurfaceRect();
		void emit('chorder-surface-ready');
	}, [surfaceVersion, emitSurfaceRect]);

	useEffect(() => {
		const surface = surfaceRef.current;
		if (!surface) {
			return;
		}

		const observer = new ResizeObserver(() => {
			emitSurfaceRect();
		});
		observer.observe(surface);

		return () => {
			observer.disconnect();
		};
	}, [surfaceVersion, emitSurfaceRect]);

	const activeAppChords: Chord[] = [];
	const finderChords: Chord[] = [];
	const finderHints: ChordHint[] = [];
	const hintsByRawPattern: Record<string, ChordHint> = {};
	const globalChords: ChordReference[] = [];
	const repeatCountHints = new Set<ChordHint>();

	for (const chordPackage of packages) {
		globalChords.push(...chordPackage.globalChords);

		for (const [relpath, file] of Object.entries(chordPackage.chordsFiles)) {
			const bundleId = relpath.split('/').slice(1, -1).join('.');
			for (const hint of file.chordHints) {
				if (chordPackage.name === '@keychord/chords-chord'
					&& 'range' in hint.pattern
					&& hint.pattern.range.prefix.length === 1
					&& normalizeToken(hint.pattern.range.prefix[0]!) === '0'
					&& hint.pattern.range.keys.every(key => /^\d$/.test(normalizeToken(key)))) {
					repeatCountHints.add(hint);
				}
				// bad check for global
				if (hint.rawPattern[0]?.toUpperCase() === hint.rawPattern[0]) {
					hintsByRawPattern[hint.rawPattern] = hint;
				}
			}

			if (filePickerActive && bundleId === 'com.apple.finder') {
				finderChords.push(...file.chords);
				finderHints.push(...file.chordHints);
			}

			if (bundleId === frontmostAppBundleId && !(filePickerActive && bundleId === 'com.apple.finder')) {
				for (const hint of file.chordHints) {
					hintsByRawPattern[hint.rawPattern] = hint;
				}

				for (const chord of file.chords) {
					activeAppChords.push(chord);
				}
			}
		}
	}

	// The native resolver visits the picker scope before app and global scopes.
	for (const hint of finderHints.toReversed()) {
		hintsByRawPattern[hint.rawPattern] = hint;
	}
	const activeChords: Chord[] = [...finderChords, ...activeAppChords, ...globalChords.map(c => c.chord)];
	// A range hint offers its prefix as an option with no text of its own. Those
	// entries go first so `findLast` reaches the key's own hint, as with `=` and `="1-9"`.
	const baseHintSequences = Object.values(hintsByRawPattern).flatMap(hint =>
		'keys' in hint.pattern
			? [{ tokens: hint.pattern.keys.map(normalizeToken), description: hint.description }]
			: 'range' in hint.pattern
				? [{ tokens: hint.pattern.range.prefix.map(normalizeToken), description: '' }]
				: [],
	).toSorted((left, right) => Number(Boolean(left.description)) - Number(Boolean(right.description)));

	const baseRangeHints = Object.values(hintsByRawPattern).flatMap(hint =>
		'range' in hint.pattern
			? [
					{
						prefix: hint.pattern.range.prefix.map(normalizeToken),
						keys: hint.pattern.range.keys.map(normalizeToken),
						description: hint.description,
						isRepeatCount: repeatCountHints.has(hint),
					},
				]
			: [],
	);

	const normalizedBufferTokens = normalizeChordTokens(chordInputState.input);
	const escapeSuggestions = getEscapeSuggestions(normalizedBufferTokens, chordMacrosData.entries);
	const normalizedActiveChordTokens = normalizeChordTokens(chordInputState.selectedInputEvent?.input ?? []);
	// Blocks stay in the buffer after a run, so only keys after them count as typing.
	const blockLength = chordInputState.blocks.at(-1) ?? 0;
	const isTyping = normalizedBufferTokens.length > blockLength;
	const startsWithBlocks = (tokens: string[]) => normalizedBufferTokens.slice(0, blockLength).every((token, index) => tokens[index] === token);
	// Failed input stays selected until the next key press, in place of an executed chord.
	const executionError = !isTyping && chordInputState.error
		? chordInputState.error.charAt(0).toUpperCase() + chordInputState.error.slice(1)
		: undefined;

	const shouldHighlightActiveChord
		= executionError !== undefined
			&& normalizedActiveChordTokens.length > 0;
	const showsBuffer = isTyping || !chordInputState.selectedInputEvent;
	const showsExecutedChord = isFloating && !showsBuffer && !shouldHighlightActiveChord;
	const selectedTokens = shouldHighlightActiveChord || showsExecutedChord
		? normalizedActiveChordTokens
		: normalizedBufferTokens;
	const floatingTokens = showsBuffer
		? normalizedBufferTokens
		: normalizedActiveChordTokens;
	const floatingQuotes = showsBuffer ? chordInputState.quotes : chordInputState.selectedInputEvent?.quotes ?? [];
	const floatingBlockEnds = startsWithBlocks(floatingTokens)
		? blockDisplayEnds(floatingTokens, floatingQuotes, chordInputState.blocks)
		: [];
	const getFloatingBlock = (index: number): BlockState | undefined =>
		index < (floatingBlockEnds.at(-1) ?? 0)
			? 'solid'
			: showsBuffer && chordInputState.openBlock && index >= (floatingBlockEnds.at(-1) ?? 0)
				? 'open'
				: undefined;
	const selectedBlockEnds = startsWithBlocks(selectedTokens) ? chordInputState.blocks : [];
	const getColumnBlock = (columnIndex: number): BlockState | undefined =>
		columnIndex < (selectedBlockEnds.at(-1) ?? 0)
			? 'solid'
			: !shouldHighlightActiveChord && chordInputState.openBlock && columnIndex >= blockLength
				? 'open'
				: undefined;
	const insertText = chordInputState.inserting ? chordInputState.quotes.at(-1) ?? '' : undefined;
	const insertShortcuts = <>
		<ActivationKeyLabel label={activationKeysLabel(activationKeys)} /> closes the quote · Esc cancels
	</>;
	const currentPrefixLength = selectedTokens.length;
	const commandPrefix = getCommandPrefix(selectedTokens);
	const commandPrefixTokens = commandPrefix.tokens;
	const defaultPlaceholderToken = defaultGlobalPrefixForPlaceholders
		? normalizeToken(defaultGlobalPrefixForPlaceholders)
		: undefined;
	const builtinHints = [
		...metaCommands,
		...loops.map(loop => ({ sequence: haltLoopTemplate.replace('{id}', String(loop.id)), name: `Halt loop ${loop.id}: ${loop.input}` })),
	].map(hint => ({ tokens: [...hint.sequence].map(normalizeToken), description: hint.name }));
	const hintSequences = [
		...baseHintSequences.map(hint => ({ ...hint, tokens: [...commandPrefixTokens, ...hint.tokens] })),
		...(commandPrefixTokens.length === 0 ? builtinHints : []),
	];
	const rangeHints = baseRangeHints.flatMap(hint => getRangeHint(hint, commandPrefix) ?? []);
	const floatingHint = hintSequences.findLast(hint =>
		hint.tokens.length === floatingTokens.length
		&& hint.tokens.every((token, index) => floatingTokens[index] === token));
	const isFloatingPlaceholderPrefix = floatingTokens.length === commandPrefixTokens.length + 1
		&& floatingTokens.at(-1) === defaultPlaceholderToken;
	const floatingDescription = chordInputState.description
		?? (isFloatingPlaceholderPrefix ? floatingHint?.description || 'More' : floatingHint?.description)
		?? (floatingTokens.length > 0 ? '...' : 'Ready for a chord');

	const maxVisibleRows = 20;
	const availableHeight = Math.max(viewportHeight - 96, 240);
	const idealKeySize = availableHeight / (maxVisibleRows + Math.max(maxVisibleRows - 1, 0) * 0.18);
	const keySize = compact ? COMPACT_KEY_SIZE : clamp(Math.floor(idealKeySize), 22, MAX_KEY_SIZE);
	const rowGap = compact
		? COMPACT_ROW_GAP
		: clamp(
				Math.floor((availableHeight - keySize * maxVisibleRows) / Math.max(maxVisibleRows - 1, 1)),
				4,
				10,
			);
	const descriptionFontSize = compact ? COMPACT_DESCRIPTION_FONT_SIZE : clamp(Math.round(keySize * 0.42), 11, 16);

	const columnCount = Math.max(1, currentPrefixLength + (shouldHighlightActiveChord || showsExecutedChord ? 0 : 1));
	const typedChordStart = Math.max(blockLength, commandPrefixTokens.length);
	const groupFreeText = isTyping || showsExecutedChord;
	const quoteKeys = new Set(quoteTextPositions(selectedTokens, floatingQuotes.length, showsBuffer && chordInputState.inserting)
		.flatMap(position => [position, position + 1]));
	const keyColumns = [];
	for (let columnIndex = 0; columnIndex < columnCount;) {
		const prefixTokens = selectedTokens.slice(0, columnIndex);
		const selectedToken = selectedTokens[columnIndex];
		const getChordKeys = (chord: Chord) => 'keys' in chord.trigger ? [...commandPrefixTokens, ...normalizeChordTokens(chord.trigger.keys)] : [];

		const matchingChords = activeChords.filter(chord =>
			prefixTokens.every((token, tokenIndex) => getChordKeys(chord)[tokenIndex] === token),
		);
		const activeTokens = new Set(
			matchingChords
				.map(chord => getChordKeys(chord)[columnIndex])
				.filter((token): token is string => Boolean(token)),
		);
		// Explicit hints are options even when their handler uses a regex trigger.
		const matchingHints = hintSequences.filter(hint =>
			prefixTokens.every((token, tokenIndex) => hint.tokens[tokenIndex] === token),
		);
		for (const hint of matchingHints) {
			const token = hint.tokens[columnIndex];
			if (token) {
				activeTokens.add(token);
			}
		}

		const matchingRanges = rangeHints.filter(
			hint =>
				hint.prefix.length === columnIndex &&
				prefixTokens.every((token, index) => hint.prefix[index] === token),
		);
		const unmatchedToken = selectedToken && !activeTokens.has(selectedToken)
			&& !matchingRanges.some(range => range.keys.includes(selectedToken))
			? selectedToken
			: undefined;
		let nextColumnIndex = columnIndex + 1;
		// Once a key has no matching continuation, group the following keys up to any insert-mode quote.
		if (groupFreeText && columnIndex >= typedChordStart && unmatchedToken && !quoteKeys.has(columnIndex)) {
			while (nextColumnIndex < selectedTokens.length && !quoteKeys.has(nextColumnIndex)) nextColumnIndex++;
		}
		const selectedLabel = nextColumnIndex === columnIndex + 1
			? selectedToken
			: selectedTokens.slice(columnIndex, nextColumnIndex);
		if (selectedToken) {
			activeTokens.add(selectedToken);
		}
		for (const range of matchingRanges) {
			for (const token of range.keys) activeTokens.delete(token);
		}

		const rows = [...activeTokens].map(token => {
			const sequenceKey = [...prefixTokens, token].join('').toLowerCase();
			const exactHint = matchingHints.findLast(
				hint => hint.tokens[columnIndex] === token && hint.tokens.length === columnIndex + 1,
			);
			const exactChord = matchingChords.find(
				chord => getChordKeys(chord)[columnIndex] === token && getChordKeys(chord).length === columnIndex + 1,
			);
			const isDefaultPlaceholderPrefix = columnIndex === commandPrefixTokens.length && token === defaultPlaceholderToken;
			const description = exactHint?.description ?? hintsByRawPattern[sequenceKey]?.description ?? exactChord?.name;

			return {
				token,
				keys: [token],
				description: description || (isDefaultPlaceholderPrefix ? exactChord?.name || 'More' : ''),
			};
		});

		for (const range of matchingRanges) {
			const token = range.label;
			// Later range hints take precedence when they use the same label.
			const existingIndex = rows.findIndex(row => row.token === token);
			if (existingIndex !== -1) rows.splice(existingIndex, 1);
			rows.push({
				token,
				keys: range.keys,
				description: range.description,
			});
		}
		const tokenOrder = sortTokens(rows.map(row => row.token).filter(token => token !== unmatchedToken));
		if (unmatchedToken) tokenOrder.unshift(unmatchedToken);
		rows.sort((left, right) => tokenOrder.indexOf(left.token) - tokenOrder.indexOf(right.token));

		keyColumns.push({
			index: columnIndex,
			rows,
			selectedToken,
			selectedLabel,
		});
		columnIndex = nextColumnIndex;
	}

	// In Instant Mode every key runs after the locked prefix, so its columns would only
	// repeat it: show just the keys that can follow. They return once it is released.
	const lockedPrefixLength = chordInputState.instantMode === true ? blockLength : 0;
	const shownColumns = keyColumns.filter(column => column.index >= lockedPrefixLength);
	// Show the most recent folded keys so the trail leaves room for the active columns.
	const collapsedColumns = getCollapseEarlierKeys()
		? shownColumns.slice(0, Math.max(0, shownColumns.length - MAX_FULL_COLUMNS))
		: [];
	const trailColumns = collapsedColumns.slice(-MAX_TRAIL_KEYS);
	const omittedKeys = collapsedColumns.length - trailColumns.length;
	const visibleColumns = shownColumns.slice(collapsedColumns.length);
	const lastColumnIndex = keyColumns.at(-1)?.index;

	// Typed quotes keep their text beside the keys; show it in place.
	const floatingKeycaps = groupFreeText ? keyColumns.flatMap(column => column.selectedLabel ? [column.selectedLabel] : []) : floatingTokens;
	const floatingDisplayTokens = withQuoteTexts(floatingKeycaps, floatingQuotes, showsBuffer && chordInputState.inserting);

	// Typing never narrows the floating bar, even when the description shortens;
	// it may shrink again after Backspace or once the buffer clears.
	useLayoutEffect(() => {
		const bar = floatingBarRef.current;
		const surface = surfaceRef.current;
		if (!bar || !surface) {
			return;
		}

		const typedTokens = isFloating && showsBuffer && normalizedBufferTokens.length > 0
			? withQuoteTexts(normalizedBufferTokens, floatingQuotes, chordInputState.inserting)
			: null;
		const floor = floatingWidthFloorRef.current;
		bar.style.minWidth = typedTokens && floor && !isDeletionOf(typedTokens, floor.tokens)
			? `min(${floor.width}px, 100% - 1.5rem)`
			: '';
		floatingWidthFloorRef.current = typedTokens && { tokens: typedTokens, width: surface.getBoundingClientRect().width };
	});

	useLayoutEffect(() => {
		emitSurfaceRect();
	}, [currentPrefixLength, shownColumns.length, keySize, rowGap, descriptionFontSize, chordPanelState.isVisible, emitSurfaceRect]);

	useLayoutEffect(() => {
		const keys = floatingKeysRef.current;
		if (keys) {
			keys.scrollLeft = keys.scrollWidth;
		}
	}, [chordInputState.input, chordInputState.quotes, chordInputState.selectedInputEvent, isFloating]);

	return (
		<div className="relative size-full bg-transparent">
			<div ref={floatingBarRef} className={isFloating ? 'absolute bottom-3 left-1/2 w-max min-w-40 max-w-[calc(100%_-_1.5rem)] -translate-x-1/2' : 'absolute left-0 top-1/2 w-max -translate-y-1/2'} style={isFloating ? undefined : { maxWidth: SIDEBAR_MAX_WIDTH }}>
				<div
					key={surfaceVersion}
					ref={surfaceRef}
					className={cn(
						'relative isolate overflow-hidden border border-white/30 bg-white/22 dark:border-white/10 dark:bg-zinc-950/24',
						isFloating
							? 'rounded-2xl px-3 py-2.5 shadow-[0_4px_12px_rgba(15,23,42,0.18)] dark:shadow-[0_4px_12px_rgba(0,0,0,0.18)]'
							: cn('rounded-l-none border-l-0', compact ? 'rounded-r-[1.25rem] px-3 py-3 pl-4' : 'rounded-r-[2rem] px-5 py-5 pl-7', 'shadow-[18px_20px_60px_rgba(15,23,42,0.18),inset_0_1px_0_rgba(255,255,255,0.42)] dark:shadow-[18px_20px_60px_rgba(0,0,0,0.18),inset_0_1px_0_rgba(255,255,255,0.04)]'),
					)}
					style={{
						// Move the native vibrancy surface offscreen too when toggled off.
						transform: chordPanelState.isVisible ? undefined : isFloating ? 'translateY(calc(100% + 40px))' : 'translateX(calc(-100% - 40px))',
						opacity: chordPanelState.isVisible ? 1 : 0,
					}}
				>
					{chordInputState.instantMode != null && (
						<div
							role="status"
							className="mb-1.5 text-center text-xs font-medium text-sky-800 dark:text-sky-200"
							title={!instantKeyName ? undefined : chordInputState.instantMode ? `Hold ${pushKeyName} to type several keys · Release ${instantKeyName} to finish` : `Release ${pushKeyName} to run the keys typed`}
						>
							{chordInputState.instantMode ? 'Instant Mode' : 'Buffering'}
						</div>
					)}
					{isFloating || escapeSuggestions ? (
						<div className="flex flex-col items-center gap-1.5" aria-live="polite">
							<div ref={floatingKeysRef} className="w-full overflow-x-hidden py-0.5">
								<div className="mx-auto flex w-max min-w-full justify-center gap-1.5">
									{floatingDisplayTokens.length > 0 ? floatingDisplayTokens.map((token, index) => {
										const block = getFloatingBlock(index);
										return (
											<Kbd
												key={`${index}-${token}`}
												className={cn(
													'h-7 min-w-7 shrink-0 rounded-md border px-1.5 text-sm shadow-sm',
													block
														? blockKeyClassName(block)
														: showsBuffer
															? 'border-border/80 bg-background/95 text-foreground'
															: executionError
																? 'border-red-400/90 bg-red-100 text-red-950 dark:border-red-400/70 dark:bg-red-500/30 dark:text-red-50'
																: 'border-emerald-400/90 bg-emerald-100 text-emerald-950 dark:border-emerald-400/70 dark:bg-emerald-500/30 dark:text-emerald-50',
													// Separates adjacent blocks, and blocks from the keys typed after them.
													index + 1 < floatingDisplayTokens.length && floatingBlockEnds.includes(index + 1) && 'mr-1.5',
												)}
											>
										{insertText !== undefined && index === floatingDisplayTokens.length - 1 ? <InsertText text={insertText} /> : <ChordKeyLabel label={token} />}
											</Kbd>
										);
									}) : (
									<Kbd
										aria-label="No key pressed"
										className="h-7 min-w-7 shrink-0 rounded-md border border-border/80 bg-background/95 px-1.5 text-sm text-foreground shadow-sm"
									/>
								)}
								</div>
							</div>
							{executionError
								? <div role="alert" className="line-clamp-2 w-full text-center text-xs leading-4 text-red-600 dark:text-red-400">{executionError}</div>
						: <div className="line-clamp-2 w-full text-center text-xs leading-4 text-foreground/90">
							{chordInputState.inserting ? <>Insert mode · {insertShortcuts}</> : floatingDescription}
						</div>}
							{escapeSuggestions && <ChordEscapeSuggestions result={escapeSuggestions} canExpand={activationKeys.leader !== 'Tab' && activationKeys.push !== 'Tab'} />}
						</div>
					) : <>
						{loops.length > 0 && (
							<div className="mb-3 flex max-h-24 flex-col gap-1 overflow-y-auto text-xs text-foreground/80">
								{loops.map(loop => (
									<div key={loop.id}>Loop {loop.id}: <code>{loop.input}</code> · Halt: <code>{haltLoopTemplate.replace('{id}', String(loop.id))}</code></div>
								))}
							</div>
						)}
					{insertText !== undefined ? (
						<div aria-label="Insert mode" className="flex max-w-96 flex-col gap-2">
							<p className="text-xs font-medium text-foreground/70">Insert mode</p>
							<div className="min-h-8 rounded-md border border-border/80 bg-background/95 px-2 py-1 font-mono text-sm text-foreground shadow-sm">
								<InsertText text={insertText} />
							</div>
							<p className="text-xs text-foreground/60">{insertShortcuts}</p>
						</div>
					) : (
					<div className="relative flex items-start">
						<div className={cn('flex items-start', trailColumns.length || compact ? 'gap-3' : 'gap-6')}>
							{collapsedColumns.length > 0 && (
								<div aria-label="Earlier keys" className="flex shrink-0 items-center gap-1 px-1 py-1 text-xs text-foreground/60" style={{ height: keySize + 8 }}>
									{omittedKeys > 0 && <span aria-label={`${omittedKeys} earlier key groups omitted`}>…</span>}
									{trailColumns.map(column => {
										const block = getColumnBlock(column.index);
										return (
											<Kbd
												key={column.index}
												className={cn('h-6 min-w-6 max-w-10 shrink-0 rounded-md border px-1 text-xs shadow-sm', block ? blockKeyClassName(block) : 'border-border/80 bg-background/95 text-foreground')}
											>
												<span className="truncate"><ChordKeyLabel label={column.selectedLabel ?? ''} /></span>
											</Kbd>
										);
									})}
									<span aria-hidden className="ml-0.5 text-foreground/40">›</span>
								</div>
							)}
							{visibleColumns.map(column => (
								<div
									key={column.index}
									className={cn('flex flex-col items-start overflow-y-auto px-1 py-1', column.index > lockedPrefixLength && selectedBlockEnds.includes(column.index) && 'ml-3')}
									style={{ gap: `${rowGap}px`, maxHeight: `${availableHeight}px`, minWidth: trailColumns.length ? keySize + 8 : undefined }}
								>
									{SHOW_DEVELOPMENT_LABEL && column.index === lockedPrefixLength
										? (
												<div className={cn('text-[10px] font-semibold tracking-[0.28em] text-foreground/55', !compact && '-mb-1')}>
													DEVELOPMENT
												</div>
											)
										: null}
									{column.rows.map(row => (
										<ChordKeyRow
											key={row.token}
											token={row.token === column.selectedToken ? column.selectedLabel : row.token}
											description={row.description}
											error={column.index === lastColumnIndex && row.keys.includes(column.selectedToken) ? executionError : undefined}
											isSelected={row.keys.includes(column.selectedToken)}
											isFailed={executionError !== undefined}
											isDimmed={Boolean(column.selectedToken) && !row.keys.includes(column.selectedToken)}
											block={getColumnBlock(column.index)}
											keySize={keySize}
											descriptionFontSize={descriptionFontSize}
											compact={compact}
										/>
									))}
								</div>
							))}
						</div>
					</div>
					)}
					</>}
				</div>
			</div>
		</div>
	);
}
