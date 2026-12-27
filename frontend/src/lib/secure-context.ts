/**
 * What the browser allows at this address. Over plain `http://` at a private IP address (`PUBLIC_URL`, see
 * docs/wiki/Installation.md) the page is no secure context: browsers give it no clipboard, no share sheet, no service
 * worker and so no installed app. Every use of those asks here first and offers nothing it cannot do; the text stays
 * on screen to copy by hand. `localhost` counts as secure, so development behaves like HTTPS.
 */

/** The parts of `window` these checks read; tests pass their own. */
export interface Browser {
	isSecureContext?: boolean;
	navigator?: {
		clipboard?: { writeText?: unknown };
		share?: unknown;
		serviceWorker?: unknown;
	};
}

const current = (): Browser => globalThis as Browser;

/** False only when the browser says so: plain `http://` at an address that is not this machine. */
export function isSecure(browser: Browser = current()): boolean {
	return browser.isSecureContext !== false;
}

/** A "copy" button works: the clipboard exists, and only in a secure context. */
export function canCopy(browser: Browser = current()): boolean {
	return isSecure(browser) && typeof browser.navigator?.clipboard?.writeText === 'function';
}

/** The share sheet exists (phones), and only in a secure context. */
export function canShare(browser: Browser = current()): boolean {
	return isSecure(browser) && typeof browser.navigator?.share === 'function';
}

/** A service worker can be registered (offline shell, installed app; M0.17 registers it only then). */
export function canInstall(browser: Browser = current()): boolean {
	return isSecure(browser) && browser.navigator?.serviceWorker !== undefined;
}
