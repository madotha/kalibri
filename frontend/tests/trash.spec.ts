import { call, checkPage, expect, initialPassword, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// The trash on a phone (M1.14): an item and a box from the overview to the trash page, restoring one, deleting one for
// good after asking (with the sign-in dialog when the server wants a fresh sign-in), and emptying the rest. Needs a
// database that was just created; the first run and the data go through the API. That only what is in the trash goes,
// the step-up, the audit entry and the access of another account are tested on the API (tests/server/trash.rs). A sign-in
// here is always fresh, so the first answer asking for the step-up is made by the test.

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: four otters guard the weir';

test('trash: restore, delete for good, empty', async ({ page, guard }) => {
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
	await call(page, 'POST', '/api/v1/admin/recovery-kit');
	await call(page, 'POST', '/api/v1/admin/recovery-kit/confirm');
	await call(page, 'POST', '/api/v1/admin/setup/complete');

	const lists = await call<{
		categories: { id: string; name: string }[];
		calibres: { id: string; name: string }[];
	}>(page, 'GET', '/api/v1/lists');
	const category = (name: string) => lists.categories.find((c) => c.name === name)?.id;
	const item = (art: string, model: string) =>
		call<{ id: string }>(page, 'POST', '/api/v1/items', { category_id: category(art), model });
	const knife = await item('Messer', 'Demo Klinge');
	const tool = await item('Werkzeug', 'Demo Zange');
	const brand = await call<{ id: string }>(page, 'POST', '/api/v1/lists/manufacturers', {
		name: 'Demo Patronen'
	});
	const product = await call<{ id: string }>(page, 'POST', '/api/v1/ammo/types', {
		category_id: category('Pistolenpatrone'),
		calibre_id: lists.calibres.find((c) => c.name === '9mm Luger')?.id,
		manufacturer_id: brand.id,
		name: 'FMJ'
	});
	const bought = await call<{ boxes: { id: string; box_no: number }[] }>(
		page,
		'POST',
		'/api/v1/ammo/purchases',
		{ lines: [{ ammo_type_id: product.id, boxes: 2, rounds_per_box: 50 }] }
	);
	for (const path of [
		`/api/v1/items/${knife.id}`,
		`/api/v1/items/${tool.id}`,
		`/api/v1/ammo/boxes/${bought.boxes[0].id}`
	])
		await call(page, 'DELETE', path);

	const button = (name: string) => page.getByRole('button', { name, exact: true });
	const heading = (name: string) => page.getByRole('heading', { name, exact: true });
	const items = page.getByRole('region', { name: 'Gegenstände', exact: true });

	await test.step('from the overview to the trash', async () => {
		await page.goto('/');
		await expect(
			page.getByText('Im Papierkorb: 2 Gegenstände, 1 Schachteln, 0 Schiessen, 0 Anlässe')
		).toBeVisible();
		await page.getByRole('link', { name: 'Papierkorb', exact: true }).click();
		await expect(heading('Papierkorb')).toBeVisible();
		await expect(items.getByText('Demo Klinge')).toBeVisible();
		await expect(items.getByText('Demo Zange')).toBeVisible();
		await expect(page.getByText('Demo Patronen FMJ #1')).toBeVisible();
		await checkPage(page);
	});

	await test.step('restore an item', async () => {
		await button('Demo Klinge wiederherstellen').click();
		await expect(page.getByRole('status')).toHaveText('Wiederhergestellt.');
		await expect(items.getByText('Demo Klinge')).toHaveCount(0);
	});

	await test.step('delete one for good: asked first, then the sign-in is confirmed', async () => {
		await button('Demo Zange endgültig löschen').click();
		await expect(page.getByRole('alert')).toContainText('«Demo Zange» endgültig löschen?');
		await checkPage(page);
		// The server would answer so after 10 minutes; here the first answer is made up, the rest is real.
		guard.allowFailedLoad(/^\/api\/v1\/trash\/items\/[^/]+$/);
		await page.route(
			`**/api/v1/trash/items/${tool.id}`,
			(route) =>
				route.fulfill({
					status: 403,
					contentType: 'application/problem+json',
					body: JSON.stringify({ code: 'step_up_required', status: 403, title: 'Forbidden' })
				}),
			{ times: 1 }
		);
		await button('Endgültig löschen').click();
		const dialog = page.getByRole('dialog', { name: 'Anmeldung bestätigen' });
		await expect(dialog).toBeVisible();
		await checkPage(page);
		await dialog.getByLabel('Passwort', { exact: true }).fill(PASSWORD);
		await dialog
			.getByLabel('Code aus der App', { exact: true })
			.fill(codeAt(secret, Math.max(nowStep(), step + 1)));
		await dialog.getByRole('button', { name: 'Bestätigen', exact: true }).click();
		await expect(page.getByRole('status')).toHaveText('Endgültig gelöscht.');
		await expect(items).toHaveCount(0);
	});

	await test.step('empty the trash', async () => {
		await button('Papierkorb leeren').click();
		await expect(page.getByRole('alert')).toContainText(
			'(0 Gegenstände, 1 Schachteln, 0 Schiessen, 0 Anlässe)'
		);
		await button('Papierkorb leeren').click();
		await expect(page.getByRole('status')).toHaveText('Papierkorb geleert.');
		await expect(page.getByText('Der Papierkorb ist leer.')).toBeVisible();
		await checkPage(page);
	});

	await test.step('the restored item is back, the rest is gone', async () => {
		const live = await call<{ items: { model: string }[] }>(page, 'GET', '/api/v1/items');
		expect(live.items.map((i) => i.model)).toEqual(['Demo Klinge']);
		const boxes = await call<{ box_no: number }[]>(page, 'GET', '/api/v1/ammo/boxes');
		expect(boxes.map((b) => b.box_no)).toEqual([2]);
	});
});
