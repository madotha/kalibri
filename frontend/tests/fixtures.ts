import {
	expect,
	test as base,
	type Browser,
	type BrowserContext,
	type Page
} from '@playwright/test';
import axe from 'axe-core';

/**
 * Every test imports `test` from here: it runs under the guards, and the checks a page goes through are here.
 * Ported from Gefuel.
 */

// WebKit: a test that opens the next page while SvelteKit still loads a style sheet or a script (preloading the code
// of a route) cancels that load, and WebKit reports it as failed, in the console or as an uncaught exception. A file
// that is really missing still counts: as "Failed to load resource". Ported from Gefuel.
const CANCELLED_PRELOAD =
	/^(Error: Unable to preload CSS for |TypeError: Importing a module script failed\.)/;

/**
 * Collects what must never happen: a request to another origin, a CSP violation, an error in the console, an uncaught
 * exception. The test fails at its end if anything was collected.
 */
export class Guard {
	private problems: string[] = [];
	private readonly allowedLoads: RegExp[] = [];

	async watch(context: BrowserContext, origin: string, browserName: string): Promise<void> {
		context.on('request', (request) => {
			const url = new URL(request.url());
			// data: and blob: stay inside the page; everything else must be the app itself.
			if (['data:', 'blob:', 'about:'].includes(url.protocol)) return;
			if (url.origin !== origin) this.problems.push(`request to another origin: ${request.url()}`);
		});
		context.on('console', (message) => {
			if (message.type() !== 'error') return;
			const text = message.text();
			// SvelteKit's route announcer sets a style attribute that the CSP blocks (app.css repeats its rules). The
			// browser's own message does not say which element it was; the listener below does, and reports the rest.
			if (/^(Applying inline style|Refused to apply (a |inline )?style)/.test(text)) {
				// WebKit under Playwright: the inspector's own style sheet is refused too.
				return;
			}
			if (browserName === 'webkit' && CANCELLED_PRELOAD.test(text)) return;
			// The browser logs every failed HTTP request as an error. Only the requests a test names are expected.
			if (text.startsWith('Failed to load resource')) {
				const path = new URL(message.location().url || 'about:blank').pathname;
				if (this.allowedLoads.some((pattern) => pattern.test(path))) return;
			}
			this.problems.push(`console error: ${text} (${message.location().url})`);
		});
		context.on('weberror', (error) => {
			// The same cancelled load, when nothing in the page was waiting for it any more.
			if (browserName === 'webkit' && CANCELLED_PRELOAD.test(error.error().message)) return;
			this.problems.push(`uncaught exception: ${error.error().message}`);
		});
		await context.addInitScript((webkit) => {
			// SvelteKit's route announcer has a style attribute that the CSP blocks (app.css repeats its rules). The
			// browser reports it once per document, when the template is parsed, without naming the element. So one
			// such report is expected; a style attribute in one of the app's own components makes a second one.
			let announcer = 0;
			document.addEventListener('securitypolicyviolation', (event) => {
				if (event.sourceFile.startsWith('web-inspector://')) return;
				if (
					event.violatedDirective === 'style-src-attr' &&
					event.target === document &&
					event.sourceFile.includes('/_app/immutable/') &&
					++announcer === 1
				)
					return;
				// The inspector's style sheet reports no source in WebKit; Chromium (desktop) would see one of the app.
				if (webkit && event.violatedDirective === 'style-src-elem' && !event.sourceFile) return;
				console.error(
					`CSP violation: ${event.violatedDirective} blocked ${event.blockedURI || 'inline'}`
				);
			});
		}, browserName === 'webkit');
	}

	/** Failed loads (HTTP error statuses) of these paths are expected in this test. */
	allowFailedLoad(...paths: RegExp[]): void {
		this.allowedLoads.push(...paths);
	}

	/** What was collected; it is not reported again. */
	take(): string[] {
		return this.problems.splice(0);
	}
}

const originOf = (baseURL: string | undefined) => new URL(baseURL ?? 'http://localhost').origin;

export const test = base.extend<{ guard: Guard }>({
	guard: [
		async ({ context, baseURL, browserName }, use) => {
			const guard = new Guard();
			// The signed-out start of every page asks /me and gets a 401 (or 403 while the password must change or
			// the second factor is missing): that is the protocol, not an error.
			guard.allowFailedLoad(/^\/api\/v1\/me$/);
			await guard.watch(context, originOf(baseURL), browserName);
			await use(guard);
			expect(guard.take(), 'requests, CSP violations and console errors').toEqual([]);
		},
		{ auto: true }
	]
});

export { expect };

/** Another device: a context like the test's own, under the same guard. Use this instead of browser.newContext(). */
export async function newDevice(browser: Browser, guard: Guard): Promise<Page> {
	const use = test.info().project.use;
	const context = await browser.newContext({ ...use, ...use.contextOptions });
	await guard.watch(context, originOf(use.baseURL), browser.browserType().name());
	return context.newPage();
}

/** The initial admin password: ./dev e2e reads it from the app's log, as the install guide says. */
export function initialPassword(): string {
	const password = process.env.E2E_ADMIN_PASSWORD;
	if (!password) throw new Error('E2E_ADMIN_PASSWORD is not set (./dev e2e sets it)');
	return password;
}

const TAP_MINIMUM = 44;
const INPUT_MINIMUM = 16;

/** Every visible interactive element is at least 44 x 44 px (rounding tolerance 0.5). */
export async function expectTapTargets(page: Page): Promise<void> {
	const small = await page.evaluate((minimum) => {
		const selector = [
			'a[href]',
			'button',
			'input:not([type=hidden])',
			'select',
			'textarea',
			'summary',
			'[role=button]',
			'[role=link]',
			'[role=tab]',
			'[role=switch]',
			'[tabindex]:not([tabindex="-1"])'
		].join(',');
		const found: string[] = [];
		for (const element of document.querySelectorAll(selector)) {
			if (element.closest('[aria-hidden="true"], [hidden], [inert]')) continue;
			// A radio button or checkbox is operated through its label.
			const target =
				element instanceof HTMLInputElement && ['radio', 'checkbox'].includes(element.type)
					? (element.closest('label') ?? element)
					: element;
			const style = getComputedStyle(target);
			if (style.display === 'none' || style.visibility === 'hidden') continue;
			const box = target.getBoundingClientRect();
			if (box.width === 0 && box.height === 0) continue;
			if (box.width < minimum - 0.5 || box.height < minimum - 0.5) {
				const label =
					(element.getAttribute('aria-label') ?? element.textContent ?? '').trim().slice(0, 30) ||
					element.getAttribute('name') ||
					element.tagName;
				found.push(
					`${element.tagName.toLowerCase()} "${label}": ${box.width.toFixed(1)} x ${box.height.toFixed(1)}`
				);
			}
		}
		return found;
	}, TAP_MINIMUM);
	expect.soft(small, `${page.url()}: smaller than ${TAP_MINIMUM} x ${TAP_MINIMUM} px`).toEqual([]);
}

/** iOS zooms into a field with a smaller text than 16 px. */
async function expectInputText(page: Page): Promise<void> {
	const small = await page.evaluate((minimum) => {
		return [...document.querySelectorAll('input, select, textarea')]
			.filter((element) => parseFloat(getComputedStyle(element).fontSize) < minimum)
			.map((element) => element.outerHTML.slice(0, 80));
	}, INPUT_MINIMUM);
	expect.soft(small, `${page.url()}: fields with text below ${INPUT_MINIMUM} px`).toEqual([]);
}

/** Nothing is wider than the window. */
async function expectNoOverflow(page: Page): Promise<void> {
	const wide = await page.evaluate(() => {
		const width = document.documentElement.clientWidth;
		const found = [...document.querySelectorAll('body *')]
			.filter((element) => {
				if (element.closest('.visually-hidden, #svelte-announcer, svg')) return false;
				const box = element.getBoundingClientRect();
				return box.width > 0 && (box.right > width + 1 || box.left < -1);
			})
			.map((element) => `${element.tagName} ${element.textContent?.trim().slice(0, 30)}`);
		return { found, scroll: document.documentElement.scrollWidth - width };
	});
	expect.soft(wide, `${page.url()}: wider than the window`).toEqual({ found: [], scroll: 0 });
}

const AXE_TAGS = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice'];

/**
 * axe on the current page: no serious or critical findings. It runs in the page itself; the ready-made AxeBuilder
 * opens a second page for every scan, which takes longer than the scan.
 */
async function expectAccessible(page: Page): Promise<void> {
	// While something fades in, its colours are not the ones people read.
	await page.evaluate(() =>
		Promise.allSettled(document.getAnimations().map((animation) => animation.finished))
	);
	const axeIn = () => page.evaluate(() => 'axe' in window);
	if (!(await axeIn())) await page.evaluate(axe.source);
	const found = await page.evaluate(async (tags) => {
		const inPage = (window as unknown as { axe: typeof axe }).axe;
		const { violations } = await inPage.run(document, {
			runOnly: { type: 'tag', values: tags },
			resultTypes: ['violations']
		});
		return violations
			.filter(({ impact }) => impact === 'serious' || impact === 'critical')
			.map(({ id, impact, help, nodes }) => ({
				rule: id,
				impact,
				help,
				targets: nodes.map((node) => node.target.join(' '))
			}));
	}, AXE_TAGS);
	expect.soft(found, `${page.url()}: axe findings`).toEqual([]);
}

/**
 * The checks every visited page goes through: the page title, axe, 44 px targets, 16 px fields, nothing wider than the window. They
 * are soft, so one run names every problem of every page. The page must be fully there: wait for its content first.
 */
export async function checkPage(page: Page): Promise<void> {
	// T7 (shoulder-surfing): the tab and the task switcher name the app, never an item or a value.
	expect.soft(await page.title(), `${page.url()}: page title`).toBe('Kalibri');
	await expectAccessible(page);
	await expectTapTargets(page);
	await expectInputText(page);
	await expectNoOverflow(page);
}

/** A request of the app's own page, with its cookies and origin. */
export async function call<T>(page: Page, method: string, path: string, body?: object): Promise<T> {
	const answer = await page.evaluate(
		async ({ method, path, body }) => {
			const response = await fetch(path, {
				method,
				headers: body ? { 'content-type': 'application/json' } : {},
				body: body ? JSON.stringify(body) : undefined
			});
			return { status: response.status, text: await response.text() };
		},
		{ method, path, body }
	);
	expect(answer.status, `${method} ${path}: ${answer.text}`).toBeLessThan(300);
	return (answer.text ? JSON.parse(answer.text) : undefined) as T;
}
