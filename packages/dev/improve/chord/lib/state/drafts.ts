import { useSyncExternalStore } from 'react';

type Drafts<T> = Readonly<Record<string, T>>;

interface DraftStore<T> {
	get: () => Drafts<T>
	update: (key: string, change: (current: T | null) => T | null) => void
	subscribe: (listener: () => void) => () => void
}

/** Storage keys of drafts start with this, so other windows can tell them from preferences. */
export const DRAFTS_KEY_PREFIX = 'chord-drafts:';

const stores = new Map<string, DraftStore<unknown>>();

function load<T>(storageKey: string, isDraft: (value: unknown) => value is T): Drafts<T> {
	try {
		const saved: unknown = JSON.parse(window.localStorage.getItem(storageKey) ?? '{}');
		if (!saved || typeof saved !== 'object') return {};
		return Object.fromEntries(Object.entries(saved).filter((entry): entry is [string, T] => isDraft(entry[1])));
	} catch {
		return {};
	}
}

function createDraftStore<T>(name: string, isDraft: (value: unknown) => value is T): DraftStore<T> {
	const storageKey = DRAFTS_KEY_PREFIX + name;
	const listeners = new Set<() => void>();
	let drafts = load(storageKey, isDraft);
	return {
		get: () => drafts,
		update: (key, change) => {
			const { [key]: previous, ...others } = drafts;
			const next = change(previous ?? null);
			if (next === (previous ?? null)) return;
			drafts = next === null ? others : { ...others, [key]: next };
			try {
				if (Object.keys(drafts).length === 0) window.localStorage.removeItem(storageKey);
				else window.localStorage.setItem(storageKey, JSON.stringify(drafts));
			} catch {
				// Without storage a draft still lasts until the window closes.
			}
			for (const listener of listeners) listener();
		},
		subscribe: listener => {
			listeners.add(listener);
			return () => listeners.delete(listener);
		},
	};
}

/**
 * Unsaved edits, by key. They live outside the page that shows them and in the window's
 * storage, so leaving the page, closing Settings or following a chord:// link keeps them.
 * An update that returns null discards that key's draft.
 */
export function useDrafts<T>(name: string, isDraft: (value: unknown) => value is T) {
	let store = stores.get(name) as DraftStore<T> | undefined;
	if (!store) {
		store = createDraftStore(name, isDraft);
		stores.set(name, store as DraftStore<unknown>);
	}
	const drafts = useSyncExternalStore(store.subscribe, store.get, store.get);
	return [drafts, store.update] as const;
}

/** Forgets what is in memory, so the next use reads storage again. For tests. */
export function resetDraftStores() {
	stores.clear();
}
