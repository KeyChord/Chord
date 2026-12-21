import {
	focusManager,
	MutationCache,
	notifyManager,
	QueryClient,
} from '@chord/com.npmjs.tanstack__react-query';

/**
 * The query client both windows use. Everything here talks to Chord's own process, so the
 * library's defaults for web apps don't fit: it holds requests back while the Mac is offline,
 * and it counts a window as revisited only when it was fully hidden before.
 */
export function createQueryClient({ onMutationError }: {
	/** Reports a failed action, unless its mutation sets `meta.inlineError` to do so itself. */
	onMutationError?: (error: unknown) => void
} = {}) {
	return new QueryClient({
		defaultOptions: {
			queries: { networkMode: 'always' },
			mutations: { networkMode: 'always' },
		},
		mutationCache: new MutationCache({
			onError: (error, _variables, _onMutateResult, mutation) => {
				if (!mutation.meta?.inlineError) onMutationError?.(error);
			},
		}),
	});
}

/** Refetches what may have changed elsewhere whenever this window becomes the active one. */
export function refetchOnFocus() {
	focusManager.setEventListener(onFocus => {
		const listener = () => onFocus();
		window.addEventListener('focus', listener);
		window.addEventListener('visibilitychange', listener);
		return () => {
			window.removeEventListener('focus', listener);
			window.removeEventListener('visibilitychange', listener);
		};
	});
}

/** Renders state changes in the task that delivers them, rather than after a timer. */
export function notifyWithoutTimers() {
	notifyManager.setScheduler(queueMicrotask);
}

/** The text of a failed call: TauRPC rejects with `{ Message }`, plugins with a string. */
export function errorMessage(error: unknown, fallback = 'Something went wrong. Try again.'): string {
	const text = typeof error === 'string'
		? error
		: error && typeof error === 'object'
			? 'Message' in error ? error.Message : 'message' in error ? error.message : undefined
			: undefined;
	return typeof text === 'string' && text.trim() ? text : fallback;
}
