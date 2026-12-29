import { readFile } from 'node:fs/promises';
import { call, checkPage, expect, initialPassword, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// Mehr → Export on a phone: the page says what a file holds, "ohne sensible Felder" comes first, and a file reaches
// the browser's download with the server's name. Contents, the step-up, the audit entry and formula neutralising are
// tested on the server (tests/server/export.rs). Needs a database that was just created; the first run goes through
// the API.

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: four owls weigh the parcels';
const SERIAL = 'DEMO-E2E-0042';

test('export: a file without and with the sensitive fields, by keyboard too', async ({ page }) => {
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
	await call(page, 'POST', '/api/v1/me/totp/confirm', {
		code: codeAt(base32Decode(setup.secret), nowStep())
	});
	await call(page, 'POST', '/api/v1/admin/recovery-kit');
	await call(page, 'POST', '/api/v1/admin/recovery-kit/confirm');
	await call(page, 'POST', '/api/v1/admin/setup/complete');
	const lists = await call<{ categories: { id: string; name: string }[] }>(
		page,
		'GET',
		'/api/v1/lists'
	);
	const firearm = lists.categories.find((c) => c.name === 'Schusswaffe');
	await call(page, 'POST', '/api/v1/items', {
		category_id: firearm?.id,
		model: 'Demo Export P1',
		serial_number: SERIAL
	});

	await test.step('the page, without sensitive fields first', async () => {
		await page.goto('/');
		await page.getByRole('link', { name: 'Export' }).click();
		await expect(page.getByRole('heading', { name: 'Export', level: 1 })).toBeVisible();
		await expect(page.getByRole('radio', { name: 'Ohne sensible Felder' })).toBeChecked();
		await checkPage(page);
		await page.getByRole('radio', { name: 'CSV' }).check();
		const download = page.waitForEvent('download');
		await page.getByRole('button', { name: 'Inventar exportieren' }).click();
		const file = await download;
		expect(file.suggestedFilename()).toMatch(/^kalibri-inventar-\d{4}-\d{2}-\d{2}\.csv$/);
		const text = await readFile(await file.path(), 'utf8');
		expect(text).toContain('Demo Export P1');
		expect(text).not.toContain(SERIAL);
		await expect(page.getByRole('status').filter({ hasText: 'heruntergeladen' })).toBeVisible();
	});

	await test.step('with the sensitive fields, by keyboard alone', async () => {
		await page.getByRole('radio', { name: 'Ohne sensible Felder' }).focus();
		await page.keyboard.press('ArrowDown');
		await expect(page.getByRole('radio', { name: /^Mit Seriennummern/ })).toBeChecked();
		await expect(page.getByText(/im Klartext\. Bewahre sie sicher auf/)).toBeVisible();
		await checkPage(page);
		const download = page.waitForEvent('download');
		await page.getByRole('button', { name: 'Alles exportieren' }).focus();
		await page.keyboard.press('Enter');
		const file = await download;
		expect(file.suggestedFilename()).toMatch(
			/^kalibri-alles-mit-sensiblen-feldern-\d{4}-\d{2}-\d{2}\.json$/
		);
		const document = JSON.parse(await readFile(await file.path(), 'utf8'));
		expect(document.items[0].sensitive.serial_number).toBe(SERIAL);
	});
});
