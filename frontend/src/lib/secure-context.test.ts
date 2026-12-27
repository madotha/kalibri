import { render } from 'svelte/server';
import { describe, expect, it } from 'vitest';
import { m } from '#lib/paraglide/messages.js';
import InsecureNotice from './InsecureNotice.svelte';
import { canCopy, canInstall, canShare, isSecure, type Browser } from './secure-context.ts';

const writeText = async () => {};
const share = async () => {};
const everything = { clipboard: { writeText }, share, serviceWorker: {} };

describe('secure context', () => {
	it('over https:// or on localhost everything the browser has is offered', () => {
		const browser: Browser = { isSecureContext: true, navigator: everything };
		expect(isSecure(browser)).toBe(true);
		expect(canCopy(browser)).toBe(true);
		expect(canShare(browser)).toBe(true);
		expect(canInstall(browser)).toBe(true);
	});

	it('over plain http:// at a private address nothing is offered, even if an object is there', () => {
		const browser: Browser = { isSecureContext: false, navigator: everything };
		expect(isSecure(browser)).toBe(false);
		expect(canCopy(browser)).toBe(false);
		expect(canShare(browser)).toBe(false);
		expect(canInstall(browser)).toBe(false);
	});

	it('what the browser lacks is not offered in a secure context either', () => {
		const browser: Browser = { isSecureContext: true, navigator: {} };
		expect(canCopy(browser)).toBe(false);
		expect(canShare(browser)).toBe(false);
		expect(canInstall(browser)).toBe(false);
		expect(canCopy({ isSecureContext: true, navigator: { clipboard: {} } })).toBe(false);
		expect(canCopy({ isSecureContext: true })).toBe(false);
	});

	it('the notice for admins says what plain http:// gives up, and only there', () => {
		const shown = render(InsecureNotice, { props: { secure: false } }).body;
		expect(shown).toContain(m.insecure_notice());
		expect(shown).toContain('role="note"');
		expect(shown).not.toContain('style=');
		expect(render(InsecureNotice, { props: { secure: true } }).body).not.toContain(
			m.insecure_notice()
		);
	});
});
