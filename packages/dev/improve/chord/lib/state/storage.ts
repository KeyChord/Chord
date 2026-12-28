export function read(key: string) {
	try {
		return window.localStorage.getItem(key);
	} catch {
		return null;
	}
}

/** Without storage, preferences keep their defaults and the appearance lasts until Chord quits. */
export function write(key: string, value: string) {
	try {
		window.localStorage.setItem(key, value);
	} catch {}
}
