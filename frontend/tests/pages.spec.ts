import type { Page } from '@playwright/test';
import { checkPage, expect, initialPassword, newDevice, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// The pages that the first run does not pass, each in the states that change its layout. Needs a database that was
// just created. The way to them (first run, invitation) goes through the API: its behaviour is tested there and in
// first-run.spec.ts.

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: seven herons count the reeds';
/** As long as a username may be, without a place to wrap. */
const LONG_NAME = 'demo-' + 'x'.repeat(59);

/** A request of the app's own page, with its cookies and origin. */
async function call<T>(page: Page, method: string, path: string, body?: object): Promise<T> {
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

test('sign-in code, security, administration, invitation and second factor', async ({
	page,
	browser,
	guard
}) => {
	await page.goto('/login');
	await expect(page.getByLabel('Benutzername', { exact: true })).toBeVisible();
	await call(page, 'POST', '/api/v1/auth/login', {
		username: 'admin',
		password: initialPassword()
	});
	await call(page, 'POST', '/api/v1/me/password', {
		current_password: initialPassword(),
		new_password: PASSWORD
	});
	const setup = await call<{ secret: string }>(page, 'POST', '/api/v1/me/totp/setup');
	const secret = base32Decode(setup.secret);
	const step = nowStep();
	await call(page, 'POST', '/api/v1/me/totp/confirm', { code: codeAt(secret, step) });
	await call(page, 'PUT', '/api/v1/admin/instance', {
		instance_name: 'Kalibri Demo',
		default_language: 'de'
	});
	await call(page, 'POST', '/api/v1/admin/setup/complete');
	await call(page, 'POST', '/api/v1/auth/logout');

	await test.step('/login: the code', async () => {
		await page.goto('/login');
		await page.getByLabel('Benutzername', { exact: true }).fill('admin');
		await page.locator('main').getByLabel('Passwort', { exact: true }).fill(PASSWORD);
		await page.getByRole('button', { name: 'Anmelden', exact: true }).click();
		const code = page.getByLabel('Code aus der App', { exact: true });
		await expect(code).toBeVisible();
		await checkPage(page);
		// A step counts once: the next one, which the server takes already.
		await code.fill(codeAt(secret, Math.max(nowStep(), step + 1)));
		await page.getByRole('button', { name: 'Bestätigen' }).click();
		await expect(page.getByText(/^Angemeldet als /)).toBeVisible();
	});

	await test.step('/security', async () => {
		await page.goto('/security');
		const off = page.getByRole('button', { name: 'Ausschalten', exact: true });
		await expect(off).toBeVisible();
		await expect(page.getByRole('group', { name: /verlangen/ })).toBeVisible();
		await checkPage(page);
		await off.click();
		await expect(
			page.getByRole('button', { name: 'Zwei-Faktor-Anmeldung ausschalten' })
		).toBeVisible();
		await checkPage(page);
	});

	let link = '';
	await test.step('/admin: a new link and an open invitation', async () => {
		await page.goto('/admin');
		await expect(page.getByText('Keine offenen Einladungen')).toBeVisible();
		await checkPage(page);
		await page.getByLabel('Für wen? (optional)').fill(LONG_NAME);
		await page.getByRole('button', { name: 'Einladung erstellen' }).click();
		await expect(page.getByLabel('Neuer Einladungslink')).toBeVisible();
		await checkPage(page);
		({ link } = await call<{ link: string }>(page, 'POST', '/api/v1/admin/invitations', {
			note: 'Demo'
		}));
	});

	const other = await newDevice(browser, guard);
	await test.step('/invite', async () => {
		await other.goto(link);
		await expect(other.getByRole('heading', { name: 'Dein Konto' })).toBeVisible();
		await checkPage(other);
		await other.getByLabel('Benutzername', { exact: true }).fill(LONG_NAME);
		await other.locator('main').getByLabel('Passwort', { exact: true }).fill(PASSWORD);
		await other.locator('main').getByLabel('Passwort wiederholen', { exact: true }).fill(PASSWORD);
		await other.getByRole('button', { name: 'Konto anlegen' }).click();
	});

	await test.step('/second-factor', async () => {
		await expect(other).toHaveURL(/\/second-factor$/);
		await expect(other.locator('code.secret')).toBeVisible();
		await checkPage(other);
	});

	await test.step('/invite: a used link', async () => {
		await other.goto('/invite');
		await expect(other.getByText(/um einen neuen Link/)).toBeVisible();
		await checkPage(other);
	});
	await other.context().close();

	await test.step('/admin: another account, a confirmation, a one-time password', async () => {
		await page.goto('/admin');
		const reset = page.getByRole('button', { name: `Passwort zurücksetzen: ${LONG_NAME}` });
		await expect(reset).toBeVisible();
		await checkPage(page);
		await reset.click();
		const confirm = page.getByRole('button', { name: 'Passwort zurücksetzen', exact: true });
		await expect(confirm).toBeVisible();
		await checkPage(page);
		await confirm.click();
		await expect(page.locator('code.secret')).toBeVisible();
		await checkPage(page);
	});
});
