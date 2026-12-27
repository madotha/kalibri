import { checkPage, expect, initialPassword, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// Needs a database that was just created (no user has signed in yet). On every page on the way: the page checks.

/** Made up for the test install, which is removed after it. */
const NEW_PASSWORD = 'demo: seven herons count the reeds';

// The guards are only worth something while they notice: a new Playwright or browser must not silence them.
test('the guards notice another origin, a CSP violation and a console error', async ({
	page,
	guard
}) => {
	await page.goto('/login');
	await expect(page.getByRole('heading', { level: 1, name: 'Anmelden' })).toBeVisible();
	expect(guard.take()).toEqual([]);

	await page.evaluate(() => {
		document.body.setAttribute('style', 'color: red');
		console.error('made-up error');
	});
	// The same app by its address: another origin, and a navigation is not held back by the CSP.
	await page.goto('http://127.0.0.1:8080/api/v1/health');

	const found: string[] = [];
	await expect
		.poll(() => found.push(...guard.take()) && found.join('\n'))
		.toEqual(expect.stringContaining('request to another origin: http://127.0.0.1:8080/'));
	expect(found.join('\n')).toContain('CSP violation: style-src-attr');
	expect(found.join('\n')).toContain('console error: made-up error');
});

test('first sign-in, new password and wizard up to the home page', async ({ page }) => {
	await page.goto('/');
	await expect(page).toHaveURL(/\/login$/);
	const username = page.getByLabel('Benutzername', { exact: true });
	const password = page.locator('main').getByLabel('Passwort', { exact: true });
	await expect(username).toBeVisible();
	await checkPage(page);

	// The sign-in with the keyboard alone.
	await page.keyboard.press('Tab');
	await expect(username).toBeFocused();
	await page.keyboard.type('admin');
	await page.keyboard.press('Tab');
	await expect(password).toBeFocused();
	await page.keyboard.type(initialPassword());
	await page.keyboard.press('Enter');

	await expect(page).toHaveURL(/\/password$/);
	const current = page.getByLabel('Aktuelles Passwort', { exact: true });
	await expect(current).toBeVisible();
	await checkPage(page);

	// The forced change, also with the keyboard alone.
	for (const [field, text] of [
		[current, initialPassword()],
		[page.getByLabel('Neues Passwort', { exact: true }), NEW_PASSWORD],
		[page.getByLabel('Neues Passwort wiederholen', { exact: true }), NEW_PASSWORD],
		[page.getByLabel('Neuer Benutzername (optional)', { exact: true }), '']
	] as const) {
		await page.keyboard.press('Tab');
		await expect(field).toBeFocused();
		await page.keyboard.type(text);
	}
	await page.keyboard.press('Enter');

	// Wizard, second factor: the code comes from the key the page shows, as in an authenticator app.
	await expect(page).toHaveURL(/\/setup$/);
	const key = page.locator('code.secret');
	await expect(key).toBeVisible();
	await checkPage(page);
	const secret = base32Decode(await key.innerText());
	await page.getByLabel('Code aus der App', { exact: true }).fill(codeAt(secret, nowStep()));
	await page.getByRole('button', { name: 'Einschalten', exact: true }).click();

	await expect(page.getByRole('list', { name: 'Wiederherstellungscodes' })).toBeVisible();
	await checkPage(page);
	await page.getByRole('button', { name: 'Ich habe die Codes gespeichert' }).click();

	const name = page.getByLabel('Name der Instanz', { exact: true });
	await expect(name).toBeVisible();
	await checkPage(page);
	await name.fill('Kalibri Demo');
	await page.getByRole('button', { name: 'Einrichtung abschliessen' }).click();

	await expect(page).toHaveURL(/:8080\/$/);
	await expect(page.getByText(/^Angemeldet als /)).toBeVisible();
	await checkPage(page);
});
