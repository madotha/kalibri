import { fileURLToPath } from 'node:url';
import type { Page } from '@playwright/test';
import { call, checkPage, expect, initialPassword, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// Mehr → Import, a desktop flow that must work on a phone: the generated workbook (testdata/import, invented data,
// with one box number twice within a product and a usage sheet) from the upload to the undo. The rules of the import, access and
// the step-up are tested on the server (tests/server/import*.rs), the wizard's choices in src/lib/import/plan.test.ts.
// Needs a database that was just created; the first run goes through the API.

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: seven herons sort the crates';

const fixture = (name: string) =>
	fileURLToPath(new URL(`../../testdata/import/${name}`, import.meta.url));

const stepHeading = (page: Page, name: string) =>
	page.getByRole('heading', { level: 2, name: new RegExp(`Schritt \\d von 8: ${name}$`) });

const next = (page: Page) => page.getByRole('button', { name: 'Weiter', exact: true });

const count = async (page: Page) => ({
	items: (await call<{ items: unknown[] }>(page, 'GET', '/api/v1/items')).items.length,
	boxes: (await call<unknown[]>(page, 'GET', '/api/v1/ammo/boxes?state=all')).length
});

test('import: from the file to the undo, with a duplicate number to resolve', async ({ page }) => {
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

	await test.step('the file', async () => {
		await page.goto('/');
		await page.getByRole('link', { name: 'Import' }).click();
		await expect(stepHeading(page, 'Datei')).toBeVisible();
		await expect(page.getByText('Noch nichts importiert.')).toBeVisible();
		await checkPage(page);
		await page.getByLabel('Datei wählen').setInputFiles(fixture('kalibri-beispiel.xlsx'));
		await expect(stepHeading(page, 'Blätter')).toBeFocused();
	});

	await test.step('sheets, columns and lists, going on by keyboard', async () => {
		const munition = page.getByRole('group', { name: 'Blatt «Amunation» ist' });
		await expect(munition.getByRole('radio', { name: 'Munition' })).toBeChecked();
		await checkPage(page);
		await next(page).focus();
		await page.keyboard.press('Enter');
		await expect(stepHeading(page, 'Spalten')).toBeFocused();
		await expect(page.getByLabel('Spalte E: InvNr')).toHaveValue('box_no');
		await checkPage(page);
		await next(page).focus();
		await page.keyboard.press('Enter');
		await expect(stepHeading(page, 'Listen')).toBeFocused();
		await expect(page.getByRole('heading', { name: 'Kaliber' })).toBeVisible();
		await checkPage(page);
		await next(page).click();
	});

	await test.step('the duplicate number is resolved', async () => {
		await expect(stepHeading(page, 'Produkte und Nummern')).toBeVisible();
		await expect(page.getByText('Noch zu lösen: 1')).toBeVisible();
		await expect(page.getByLabel('Zeile 102', { exact: true })).toHaveValue('keep');
		await checkPage(page);
		await page
			.getByLabel('Zeile 103', { exact: true })
			.selectOption({ label: 'Neue Nummer geben' });
		await expect(page.getByText('Alle doppelten Nummern sind gelöst.')).toBeVisible();
		await expect(page.getByText(/bekommt die Nummer \d+/)).toBeVisible();
		await checkPage(page);
		await next(page).click();
	});

	await test.step('a weapon of the usage sheet becomes a borrowed weapon', async () => {
		await expect(stepHeading(page, 'Waffen und Munition')).toBeVisible();
		const weapon = page.getByLabel('Was wird aus «Demo Defense Leihpistole Verein»');
		await expect(weapon).toHaveValue('');
		await checkPage(page);
		await weapon.selectOption({ label: 'Neu anlegen als Leihwaffe' });
		await expect(
			page.getByText('Wird als Leihwaffe angelegt und als «zu ergänzen» markiert.')
		).toBeVisible();
		await next(page).click();
	});

	await test.step('the preview and the import', async () => {
		await expect(stepHeading(page, 'Vorschau')).toBeVisible();
		await expect(page.getByText('Kaufdatum: liegt in der Zukunft')).toBeVisible();
		await checkPage(page);
		expect(await count(page), 'nothing written before').toEqual({ items: 0, boxes: 0 });
		await page.getByRole('button', { name: 'Importieren', exact: true }).click();
		await expect(stepHeading(page, 'Ergebnis')).toBeVisible();
		await expect(page.getByRole('button', { name: 'Import rückgängig machen' })).toBeVisible();
		await checkPage(page);
		const imported = await count(page);
		expect(imported.items).toBeGreaterThan(30);
		expect(imported.boxes).toBeGreaterThan(250);
	});

	await test.step('undone from the list of imports', async () => {
		await page.getByRole('button', { name: 'Weitere Datei importieren' }).click();
		const batch = page.getByRole('listitem').filter({ hasText: 'kalibri-beispiel.xlsx' });
		await batch.getByRole('button', { name: 'Import rückgängig machen' }).click();
		await checkPage(page);
		await batch.getByRole('button', { name: 'Ja, rückgängig machen' }).click();
		await expect(batch.getByText(/^Rückgängig gemacht am/)).toBeVisible();
		expect(await count(page)).toEqual({ items: 0, boxes: 0 });
	});
});
