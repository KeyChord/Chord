import type { BackendParameters } from './backend.ts';

/** A story's backend, checked against the states and procedures it replaces. */
export function backend(parameters: BackendParameters) {
	return { backend: parameters };
}
