import type { Locator } from '@playwright/test';
import { call, checkPage, expect, initialPassword, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// Schiessen on a phone (M2.3): three lines in one session with the boxes they will take, a chosen box with the hint for
// an older one, the shortage dialog, a draft that survives a reload and a save without a connection, then the saved
// session: edit with defective rounds and their cause (shown on the product), the trash and its undo, "Wie letztes Mal" with the keyboard alone, the weapon's count and history
// with the list sorted by it, and deleting for good. Needs a
// database that was just created; the first run and the master data go through the API. Allocation, the ledger, the
// double submit and the access rules are tested on the API (tests/server/range_sessions.rs) and in calc. A wide
// window has a table instead (session-table.spec.ts): in the desktop's engine this runs in a narrow one.

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: four otters guard the weir';

interface Named {
	id: string;
	name: string;
}

test('a session with three weapons', async ({ page, context, guard, isMobile }) => {
	if (!isMobile) await page.setViewportSize({ width: 412, height: 915 });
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

	// Invented master data.
	const lists = await call<{ categories: Named[]; calibres: Named[] }>(
		page,
		'GET',
		'/api/v1/lists'
	);
	const idOf = (entries: Named[], name: string) => {
		const found = entries.find((e) => e.name === name);
		expect(found, name).toBeDefined();
		return (found as Named).id;
	};
	const firearm = idOf(lists.categories, 'Schusswaffe');
	const nine = idOf(lists.calibres, '9mm Luger');
	const small = idOf(lists.calibres, '.22 LR');
	const brand = await call<Named>(page, 'POST', '/api/v1/lists/manufacturers', {
		name: 'Demo Marke'
	});
	await call(page, 'POST', '/api/v1/lists/places', { name: 'Demo Schiessstand' });
	for (const [model, calibre, ownership] of [
		['Demo Pistole Eins', nine, 'own'],
		['Demo Pistole Zwei', nine, 'own'],
		['Demo Leihpistole', small, 'borrowed']
	]) {
		await call(page, 'POST', '/api/v1/items', {
			category_id: firearm,
			model,
			calibre_ids: [calibre],
			ownership
		});
	}
	const product = async (calibre: string, name: string) =>
		(
			await call<{ id: string }>(page, 'POST', '/api/v1/ammo/types', {
				category_id: idOf(lists.categories, 'Pistolenpatrone'),
				calibre_id: calibre,
				manufacturer_id: brand.id,
				name
			})
		).id;
	const range = await product(nine, 'Range 124');
	const plinking = await product(small, 'Plinking 40');
	const buy = (type: string, boxes: number, price: number) =>
		call(page, 'POST', '/api/v1/ammo/purchases', {
			date: '2026-01-10',
			lines: [{ ammo_type_id: type, boxes, rounds_per_box: 50, price: { per_box: price } }]
		});
	await buy(range, 2, 2000);
	await buy(plinking, 1, 500);

	const button = (name: string) => page.getByRole('button', { name, exact: true });
	const link = (name: string) => page.getByRole('link', { name, exact: true });
	const heading = (name: string) => page.getByRole('heading', { name, exact: true });
	const line = (number: number) => page.getByRole('region', { name: `Zeile ${number}` });
	const shots = (at: Locator) => at.getByRole('textbox', { name: 'Schuss', exact: true });
	const pick = async (at: Locator, label: string, choice: string | RegExp) => {
		await at.getByRole('combobox', { name: label, exact: true }).click();
		await at.getByRole('option', { name: choice }).click();
	};
	const save = () => button('Speichern').click();

	await test.step('three lines with the boxes they take, and too few rounds on the third', async () => {
		await page.goto('/');
		await link('Schiessen erfassen').click();
		await expect(line(1)).toBeVisible();
		await checkPage(page);
		await pick(page.locator('form'), 'Ort', 'Demo Schiessstand');

		await pick(line(1), 'Waffe', 'Demo Pistole Eins');
		// What fits the weapon comes first, with its stock.
		await line(1).getByRole('combobox', { name: 'Munition', exact: true }).click();
		await expect(line(1).getByRole('option').first()).toHaveText(
			'Demo Marke Range 124 · 9mm Luger – 100 Schuss, Schachteln: 2'
		);
		await line(1).getByRole('option').first().click();
		await line(1).getByRole('button', { name: 'Schuss: 20', exact: true }).click();
		await expect(line(1).getByText('Aus: #1 (20 von 50)')).toBeVisible();

		await button('Zeile hinzufügen').click();
		await pick(line(2), 'Waffe', 'Demo Pistole Zwei');
		await pick(line(2), 'Munition', /^Demo Marke Range 124/);
		await shots(line(2)).fill('40');
		await expect(line(2).getByText('Aus: #1 (30 von 30), #2 (10 von 50)')).toBeVisible();

		await button('Zeile hinzufügen').click();
		await pick(line(3), 'Waffe', 'Demo Leihpistole (Leihwaffe)');
		await pick(line(3), 'Munition', /^Demo Marke Plinking 40/);
		await shots(line(3)).fill('60');
		await expect(line(3).getByText('Nicht genug an Lager: 10 Schuss fehlen.')).toBeVisible();
		await expect(page.getByText('Total: 120 Schuss · CHF 29.00')).toBeVisible();
		await checkPage(page);
	});

	await test.step('a newer box chosen: a hint, no block', async () => {
		await line(2).getByText('Schachteln wählen').click();
		const second = line(2).getByRole('textbox', { name: 'Aus Schachtel #2', exact: true });
		await second.fill('30');
		await expect(line(2).getByText('Gewählt: 30 von 40 Schuss')).toBeVisible();
		await second.fill('40');
		await expect(line(2).getByText('#1 ist älter')).toBeVisible();
		await expect(line(2).getByText('Aus: #2 (40 von 50)')).toBeVisible();
		await checkPage(page);
	});

	await test.step('the draft survives a reload and a save without a connection', async () => {
		await page.reload();
		await expect(shots(line(3))).toHaveValue('60');
		await expect(line(2).getByText('Aus: #2 (40 von 50)')).toBeVisible();
		await save();
		await expect(heading('Zu wenig Munition')).toBeVisible();
		await checkPage(page);
		await button('10 nicht zugeordnet lassen').click();
		await expect(line(3).getByText('10 Schuss bleiben nicht zugeordnet.')).toBeVisible();

		guard.allowFailedLoad(/^\/api\/v1\/range-sessions$/);
		await context.setOffline(true);
		await save();
		await expect(page.getByRole('alert')).toHaveText(/^Keine Verbindung\. Der Entwurf bleibt/);
		await checkPage(page);
		await context.setOffline(false);
		await page.reload();
		await expect(shots(line(1))).toHaveValue('20');
		await expect(line(3).getByText('10 Schuss bleiben nicht zugeordnet.')).toBeVisible();
		await save();
		await expect(page.getByText('3 Zeilen, 120 Schuss, CHF 29.00 gebucht')).toBeVisible();
		await expect(page.getByText('10 Schuss nicht zugeordnet')).toBeVisible();
		await checkPage(page);
		expect(await call<unknown[]>(page, 'GET', '/api/v1/range-sessions')).toHaveLength(1);
	});

	await test.step('edit with defective rounds and their cause, then the trash and its undo', async () => {
		await link('Schiessen bearbeiten').click();
		await expect(shots(line(1))).toHaveValue('20');
		await shots(line(1)).fill('10');
		// Two duds: out of the stock and paid, but no shots.
		await line(1).getByText('Defekte Munition').click();
		await line(1).getByRole('textbox', { name: 'Defekt', exact: true }).fill('2');
		await line(1)
			.getByRole('textbox', { name: 'Ursache (optional)', exact: true })
			.fill('Zündversager');
		// The line keeps the boxes it had; the two duds come on top of the ten shots.
		await expect(line(1).getByText('Aus: #2 (10 von 10), #1 (2 von 50)')).toBeVisible();
		await expect(page.getByText(/^Total: 110 Schuss · CHF\s25\.80 · 2 defekt/)).toBeVisible();
		await checkPage(page);
		await save();
		await expect(page.getByText('3 Zeilen, 110 Schuss, CHF 25.80 gebucht')).toBeVisible();
		await expect(page.getByText('2 defekt · Zündversager')).toBeVisible();
		// The product lists them, so that a bad batch shows.
		const saved = page.url();
		await page.goto(`/ammo/types/${range}`);
		await expect(page.getByText('Zündversager · beim Schiessen')).toBeVisible();
		await checkPage(page);
		await page.goto(saved);
		await button('In den Papierkorb').click();
		await checkPage(page);
		await button('In den Papierkorb').click();
		await expect(page.getByText('Noch kein Schiessen erfasst.')).toBeVisible();
		await button('Rückgängig').click();
		await expect(page.getByRole('link', { name: /110 Schuss/ })).toBeVisible();
		await checkPage(page);
	});

	await test.step('like last time, with the keyboard alone', async () => {
		await link('Schiessen erfassen').click();
		await button('Wie letztes Mal').focus();
		await page.keyboard.press('Enter');
		await expect(line(3).getByRole('combobox', { name: 'Waffe', exact: true })).toHaveValue(
			'Demo Leihpistole (Leihwaffe)'
		);
		await expect(shots(line(1))).toHaveValue('');
		for (const number of [1, 2]) {
			await shots(line(number)).focus();
			await page.keyboard.type('5');
		}
		await line(3).getByRole('button', { name: 'Zeile 3 entfernen' }).focus();
		await page.keyboard.press('Enter');
		await shots(line(2)).focus();
		await page.keyboard.press('Enter');
		await expect(page.getByText('2 Zeilen, 10 Schuss, CHF 4.00 gebucht')).toBeVisible();
	});

	await test.step("the weapon's page: how much and when, and the list sorted by use", async () => {
		// The saved session, where the next step goes on.
		const saved = page.url();
		await page.goto('/items');
		await page.getByLabel('Sortieren', { exact: true }).selectOption({ label: 'Schusszahl' });
		const rows = page.locator('a.row');
		// Within its group: "Eins" was shot 10 + 5 times, "Zwei" 40 + 5 times.
		await expect(rows.first()).toContainText('Demo Pistole Zwei');
		await expect(rows.first()).toContainText('45 Schuss');
		await checkPage(page);
		await rows.first().click();
		await expect(page.getByText('45 Schuss', { exact: true })).toBeVisible();
		await expect(page.getByRole('table', { name: 'Schuss pro Jahr und Monat' })).toBeVisible();
		await checkPage(page);
		await page
			.getByRole('link', { name: /Demo Schiessstand/ })
			.first()
			.click();
		await expect(button('In den Papierkorb')).toBeVisible();
		await page.goto(saved);
	});

	await test.step('deleted for good from the trash', async () => {
		await button('In den Papierkorb').click();
		await button('In den Papierkorb').click();
		await expect(button('Rückgängig')).toBeVisible();
		await page.goto('/trash');
		await expect(heading('Schiessen')).toBeVisible();
		await checkPage(page);
		await page.getByRole('button', { name: /^Schiessen vom .* endgültig löschen$/ }).click();
		await button('Endgültig löschen').click();
		await expect(page.getByText('Der Papierkorb ist leer.')).toBeVisible();
	});
});
