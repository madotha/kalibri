import type { Page } from '@playwright/test';
import { call, checkPage, expect, initialPassword, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

/**
 * The installed app: what only a browser can show. What may be cached, when a pull counts and what the manifest says
 * are unit tests (src/lib/pwa, src/lib/motion); the headers are the server's tests. The tests run in this order on one
 * database that was just created.
 */

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: seven herons count the reeds';
/** Of the account the first test sets up: each signs in once. */
let recoveryCodes: string[] = [];

/** The first run through the API (its behaviour is tested in first-run.spec.ts). */
async function signedInAdmin(page: Page): Promise<void> {
	await page.goto('/login');
	await expect(page.getByLabel('Benutzername', { exact: true })).toBeVisible();
	const first = initialPassword();
	await call(page, 'POST', '/api/v1/auth/login', { username: 'admin', password: first });
	await call(page, 'POST', '/api/v1/me/password', {
		current_password: first,
		new_password: PASSWORD
	});
	const setup = await call<{ secret: string }>(page, 'POST', '/api/v1/me/totp/setup');
	const code = codeAt(base32Decode(setup.secret), nowStep());
	({ recovery_codes: recoveryCodes } = await call<{ recovery_codes: string[] }>(
		page,
		'POST',
		'/api/v1/me/totp/confirm',
		{ code }
	));
	await call(page, 'PUT', '/api/v1/admin/instance', {
		instance_name: 'Kalibri Demo',
		default_language: 'de'
	});
	await call(page, 'POST', '/api/v1/admin/recovery-kit');
	await call(page, 'POST', '/api/v1/admin/recovery-kit/confirm');
	await call(page, 'POST', '/api/v1/admin/setup/complete');
}

test.describe('with the service worker', () => {
	test.use({ serviceWorkers: 'allow' });

	/** Waits until the service worker is active and controls this page (it claims on activation). */
	async function controlled(page: Page): Promise<void> {
		await page.evaluate(() => navigator.serviceWorker.ready);
		await page.waitForFunction(() => navigator.serviceWorker.controller !== null);
	}

	/** Every cached path, per cache. */
	const cached = (page: Page) =>
		page.evaluate(async () => {
			const found: { cache: string; path: string }[] = [];
			for (const name of await caches.keys()) {
				for (const request of await (await caches.open(name)).keys()) {
					found.push({ cache: name, path: new URL(request.url).pathname });
				}
			}
			return found;
		});

	test('installs, keeps the shell and nothing of /api, opens offline and offers an update', async ({
		page,
		context,
		guard
	}) => {
		await signedInAdmin(page);

		await test.step('the worker takes over; manifest and icons load', async () => {
			await page.goto('/');
			await controlled(page);
			const manifest = await page.evaluate(async () => {
				const link = document.querySelector<HTMLLinkElement>('link[rel="manifest"]');
				const answer = await fetch(link?.href ?? '');
				const { icons } = (await answer.json()) as { icons: { src: string }[] };
				const statuses = await Promise.all(icons.map(async ({ src }) => (await fetch(src)).status));
				return { type: answer.headers.get('content-type'), statuses };
			});
			expect(manifest).toEqual({
				type: 'application/manifest+json',
				statuses: [200, 200, 200, 200]
			});
		});

		await test.step('signed in and every page visited: no /api in any cache', async () => {
			for (const [path, seen] of [
				['/', /^Angemeldet als /],
				['/items', 'Neuer Gegenstand'],
				['/security', 'Zwei-Faktor-Anmeldung'],
				['/admin', 'Keine offenen Einladungen']
			] as const) {
				await page.goto(path);
				await expect(page.getByText(seen).first()).toBeVisible();
			}
			const entries = await cached(page);
			const paths = entries.map(({ path }) => path);
			expect(paths).toContain('/index.html');
			expect(paths).toContain('/manifest.webmanifest');
			expect(paths.some((path) => path.startsWith('/_app/immutable/'))).toBe(true);
			expect(paths.filter((path) => path === '/api' || path.startsWith('/api/'))).toEqual([]);
			// One cache, this app's, of this version.
			const names = [...new Set(entries.map(({ cache }) => cache))];
			expect(names).toEqual([expect.stringMatching(/^kalibri-shell-/)]);
		});

		await test.step('without a connection the app opens and says so', async () => {
			guard.allowFailedLoad(/^\/api\/v1\//, /^\/index\.html$/);
			await context.setOffline(true);
			await page.goto('/security');
			const problem = page.getByRole('alert').filter({ hasText: 'Keine Verbindung zum Server.' });
			await expect(problem.first()).toBeVisible();
			await checkPage(page);
			const api = await page.evaluate(() =>
				fetch('/api/v1/me').then(
					() => 'answered',
					() => 'failed'
				)
			);
			expect(api).toBe('failed');
			// Back online, the app loads again by itself.
			await context.setOffline(false);
			await expect(problem).toHaveCount(0);
			await expect(page.getByRole('heading', { name: 'Zwei-Faktor-Anmeldung' })).toBeVisible();
		});

		await test.step('a new worker waits until the person asks for it', async () => {
			await page.goto('/');
			await controlled(page);
			const notice = page.getByRole('status').filter({ hasText: 'Neue Version verfügbar' });
			await expect(notice).toHaveCount(0);
			// The same file under another address is a new worker to the browser.
			await page.evaluate(async () => {
				(window as unknown as { before: boolean }).before = true;
				await navigator.serviceWorker.register('/service-worker.js?next');
			});
			await expect(notice).toBeVisible();
			await checkPage(page);
			await notice.getByRole('button', { name: 'Neu laden' }).click();
			// The new worker takes over and the page loads again.
			await page.waitForFunction(() => !('before' in window));
			await expect(page.getByText(/^Angemeldet als /)).toBeVisible();
		});
	});
});

test.describe('pull to refresh', () => {
	/** A finger at the top of the page that goes down by `way` px and stays there. */
	const pull = (page: Page, way: number) =>
		page
			.locator('main h1')
			.first()
			.evaluate((element, down) => {
				const send = (type: string, y: number) =>
					element.dispatchEvent(
						Object.assign(new Event(type, { bubbles: true }), {
							touches: [{ clientX: 100, clientY: 40 + y }]
						})
					);
				send('touchstart', 0);
				send('touchmove', down / 2);
				send('touchmove', down);
			}, way);
	const letGo = (page: Page) =>
		page
			.locator('main h1')
			.first()
			.evaluate((element) =>
				element.dispatchEvent(
					Object.assign(new Event('touchend', { bubbles: true }), { touches: [] })
				)
			);
	const mark = (page: Page) => page.locator('[data-pull-refresh]');

	/** A second sign-in of the account of the test before, with a recovery code: no wait for the next code step. */
	async function signInAgain(page: Page, nth: number): Promise<void> {
		await page.goto('/login');
		await expect(page.getByLabel('Benutzername', { exact: true })).toBeVisible();
		await call(page, 'POST', '/api/v1/auth/login', { username: 'admin', password: PASSWORD });
		await call(page, 'POST', '/api/v1/auth/totp', { code: recoveryCodes[nth] });
	}

	test('in the installed app a pull shows what is new and keeps what is typed', async ({
		page
	}) => {
		// As iOS marks a page opened from the Home Screen.
		await page.addInitScript(() => Object.defineProperty(navigator, 'standalone', { value: true }));
		await signInAgain(page, 0);
		await page.goto('/admin');
		await expect(page.getByText('Keine offenen Einladungen')).toBeVisible();
		const note = page.getByLabel('Für wen? (optional)');
		await note.fill('noch nicht gespeichert');
		await note.blur();
		// As from another device.
		await call(page, 'POST', '/api/v1/admin/invitations', { note: 'Demo von nebenan' });

		await pull(page, 60);
		await expect(mark(page)).toHaveAttribute('data-pull-refresh', 'pulled');
		await letGo(page);
		await expect(mark(page)).toHaveAttribute('data-pull-refresh', 'rest');
		await expect(page.getByText('Demo von nebenan')).toHaveCount(0);

		await pull(page, 200);
		await expect(mark(page)).toHaveAttribute('data-pull-refresh', 'full');
		await expect(mark(page)).toBeInViewport();
		await letGo(page);
		await expect(page.getByText('Demo von nebenan')).toBeVisible();
		await expect(note).toHaveValue('noch nicht gespeichert');
		await expect(mark(page)).toBeHidden();

		// Not under an open dialog.
		await page.evaluate(() => {
			const dialog = document.createElement('dialog');
			document.body.append(dialog);
			dialog.showModal();
		});
		await pull(page, 200);
		await expect(mark(page)).toHaveAttribute('data-pull-refresh', 'rest');
	});

	test('in a browser the gesture is the browser’s own', async ({ page }) => {
		await signInAgain(page, 1);
		await page.goto('/admin');
		await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
		await expect(mark(page)).toHaveCount(0);
	});
});
