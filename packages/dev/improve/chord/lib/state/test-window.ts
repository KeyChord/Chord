import { afterAll } from "bun:test";

/**
 * Stands in for the browser until a test file ends. TauRPC needs `Proxy` as it loads, so call
 * this before importing a page; server rendering never runs the effects that need more.
 */
export function stubWindow() {
	const previousWindow = globalThis.window;
	globalThis.window = {
		innerHeight: 720,
		Proxy,
		navigator: { userAgent: "Macintosh" },
		screen: {},
	} as unknown as Window & typeof globalThis;
	afterAll(() => {
		globalThis.window = previousWindow;
	});
}
