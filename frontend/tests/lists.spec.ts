import { call, checkPage, expect, initialPassword, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// Mehr → Listen on a phone: making an entry from a picker, and the settings page in each state that changes its layout.
// Needs a database that was just created; the first run goes through the API (first-run.spec.ts tests it). What the
// server refuses and what a merge moves is tested there (tests/server/lists.rs).

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: nine finches sort the seeds';

test('lists: a calibre made from a picker, keyboard entry, merge, delete', async ({
	page,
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
	await call(page, 'POST', '/api/v1/me/totp/confirm', {
		code: codeAt(base32Decode(setup.secret), nowStep())
	});
	await call(page, 'POST', '/api/v1/admin/recovery-kit');
	await call(page, 'POST', '/api/v1/admin/recovery-kit/confirm');
	await call(page, 'POST', '/api/v1/admin/setup/complete');

	const row = (name: string) => page.getByRole('button', { name, exact: true });
	const name = page.getByRole('textbox', { name: 'Name', exact: true });
	const save = page.getByRole('button', { name: 'Speichern', exact: true });
	const saved = page.getByText('Gespeichert.');

	await test.step('the starting values', async () => {
		await page.goto('/');
		await page.getByRole('link', { name: 'Listen' }).click();
		await expect(row('Zubehör')).toBeVisible();
		await expect(row('Schalldämpfer')).toBeVisible();
		await checkPage(page);
		await row('Messer').click();
		await page.getByRole('button', { name: 'Neue Unterklasse' }).click();
		await expect(name).toHaveValue('');
		await checkPage(page);
	});

	await test.step('a calibre made from the picker', async () => {
		await page.getByRole('radio', { name: 'Kaliber' }).check();
		await page.getByRole('button', { name: /^12\/76/ }).click();
		const picker = page.getByRole('combobox', { name: 'Kaliber hinzufügen' });
		await picker.fill('Demo 10/89');
		const create = page.getByRole('option', { name: 'Neu anlegen: «Demo 10/89»' });
		await expect(create).toBeVisible();
		await checkPage(page);
		await create.click();
		await expect(row('Entfernen: Demo 10/89')).toBeVisible();
		// The alias finds its calibre, and nothing new is offered for it.
		await picker.fill('9mm para');
		await expect(page.getByRole('option', { name: '9mm Luger' })).toBeVisible();
		await expect(page.getByRole('option', { name: /^Neu anlegen/ })).toHaveCount(0);
		await picker.press('Escape');
		await save.click();
		await expect(saved).toBeVisible();
		await expect(row('Demo 10/89')).toBeVisible();
	});

	await test.step('with the keyboard alone: two manufacturers, one merged into the other', async () => {
		await page.getByRole('radio', { name: 'Kaliber' }).focus();
		await page.keyboard.press('ArrowRight');
		await expect(page.getByRole('heading', { name: 'Hersteller' })).toBeVisible();
		for (const maker of ['Demo Werke', 'Demo Werk AG']) {
			await page.getByRole('button', { name: 'Neuer Eintrag' }).focus();
			await page.keyboard.press('Enter');
			await expect(name).toBeFocused();
			await page.keyboard.type(maker);
			await page.keyboard.press('Enter');
			await expect(row(maker)).toBeVisible();
		}
		await row('Demo Werk AG').press('Enter');
		const into = page.getByRole('combobox', { name: 'Zusammenführen mit' });
		await into.focus();
		await page.keyboard.type('werke');
		await page.keyboard.press('Enter');
		await expect(page.getByText(/«Demo Werk AG» geht in «Demo Werke» auf/)).toBeVisible();
		await checkPage(page);
		await page.getByRole('button', { name: 'Jetzt zusammenführen' }).press('Enter');
		await expect(page.getByText('Zusammengeführt.')).toBeVisible();
		await expect(row('Demo Werk AG')).toHaveCount(0);
	});

	await test.step('a draft survives a reload', async () => {
		await page.getByRole('radio', { name: 'Kaufort' }).check();
		await page.getByRole('button', { name: 'Neuer Eintrag' }).click();
		await name.fill('Demo Laden');
		await page.reload();
		await page.getByRole('radio', { name: 'Kaufort' }).check();
		await page.getByRole('button', { name: 'Neuer Eintrag' }).click();
		await expect(name).toHaveValue('Demo Laden');
		await checkPage(page);
		await save.click();
		await expect(saved).toBeVisible();
	});

	await test.step('a place and its facility with a rate', async () => {
		await page.getByRole('radio', { name: 'Orte' }).check();
		await page.getByRole('button', { name: 'Neuer Eintrag' }).click();
		await name.fill('Schiessanlage Beispiel');
		await save.click();
		await expect(saved).toBeVisible();
		await row('Schiessanlage Beispiel').click();
		await page.getByRole('button', { name: 'Neue Anlage' }).click();
		// The place's own form is closed by now: one name field.
		await name.fill('Halle 25 m');
		await page.getByLabel('Miete pro Stunde (optional)').fill('12,5');
		await checkPage(page);
		await save.click();
		await expect(saved).toBeVisible();
		await expect(
			page.getByRole('button', { name: /^Halle 25 m CHF\s12\.50 pro Stunde$/ })
		).toBeVisible();
	});

	await test.step('an entry in use is not deleted', async () => {
		guard.allowFailedLoad(/^\/api\/v1\/lists\/entries\/calibres\//);
		await page.getByRole('radio', { name: 'Kaliber' }).check();
		await page.getByRole('button', { name: /^\.38 Special/ }).click();
		await row('Löschen').click();
		await row('Endgültig löschen').click();
		await expect(page.getByText(/wird noch verwendet/)).toBeVisible();
		await checkPage(page);
	});
});
