import { call, checkPage, expect, initialPassword, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// The overview on the start page, on a phone (M1.14): the open tasks (the backup key still on the server, an accessory
// on no weapon, a box without a price), the stock per calibre, the counts per kind and the values; discreet mode hides
// the counts and the money; the task leads to the free accessories. Needs a database that was just created; the first
// run and the data go through the API. The numbers, their rules and the access of another account are tested on the
// API (tests/server/overview.rs).

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: four otters guard the weir';

test('overview: tasks, stock, values, discreet mode', async ({ page }) => {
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

	const heading = (name: string) => page.getByRole('heading', { name, exact: true });
	const button = (name: string) => page.getByRole('button', { name, exact: true });
	const link = (name: string) => page.getByRole('link', { name, exact: true });
	const tasks = page.getByRole('region', { name: 'Offene Aufgaben', exact: true });
	const stock = page.getByRole('region', { name: 'Munition nach Kaliber', exact: true });
	const values = page.getByRole('region', { name: 'Werte', exact: true });

	await test.step('a new instance: only the backup key is left to do', async () => {
		await page.goto('/');
		await expect(heading('Übersicht')).toBeVisible();
		// The install made the backup key pair; the kit carries the private key, which should leave the server.
		await expect(tasks.getByText(/^Den privaten Backup-Schlüssel/)).toBeVisible();
		await expect(stock.getByText('Keine Munition an Lager.')).toBeVisible();
		await expect(page.getByText('Noch keine eigenen, aktiven Gegenstände.')).toBeVisible();
		await checkPage(page);
	});

	await test.step('with items and ammunition', async () => {
		const lists = await call<{
			categories: { id: string; name: string }[];
			calibres: { id: string; name: string }[];
		}>(page, 'GET', '/api/v1/lists');
		const category = (name: string) => lists.categories.find((c) => c.name === name)?.id;
		const calibre = (name: string) => lists.calibres.find((c) => c.name === name)?.id;
		for (const [art, model, price] of [
			['Schusswaffe', 'Demo P17', 48_000],
			['Zubehör', 'Demo Magazin', 4_500]
		] as const) {
			await call(page, 'POST', '/api/v1/items', {
				category_id: category(art),
				model,
				paid_price_rappen: price
			});
		}
		const brand = await call<{ id: string }>(page, 'POST', '/api/v1/lists/manufacturers', {
			name: 'Demo Patronen'
		});
		const product = (art: string, cal: string, name: string) =>
			call<{ id: string }>(page, 'POST', '/api/v1/ammo/types', {
				category_id: category(art),
				calibre_id: calibre(cal),
				manufacturer_id: brand.id,
				name
			});
		const nine = await product('Pistolenpatrone', '9mm Luger', 'FMJ');
		const rimfire = await product('Kleinkaliber', '.22 LR', 'Standard');
		await call(page, 'POST', '/api/v1/ammo/purchases', {
			lines: [
				{ ammo_type_id: nine.id, boxes: 2, rounds_per_box: 50, price: { per_box: 1_425 } },
				{ ammo_type_id: rimfire.id, boxes: 1, rounds_per_box: 500 }
			]
		});

		await page.reload();
		await expect(link('Zubehör zuordnen (1)')).toBeVisible();
		await expect(link('Schachteln ohne Preis: 1')).toBeVisible();
		await expect(stock.getByText('9mm Luger')).toBeVisible();
		await expect(stock.getByText('100 Schuss · Schachteln: 2 · CHF 28.50')).toBeVisible();
		await expect(stock.getByText('500 Schuss · Schachteln: 1 · CHF 0.00')).toBeVisible();
		await expect(page.getByText('Schusswaffe', { exact: true })).toBeVisible();
		await expect(values.getByText('CHF 525.00')).toBeVisible();
		await expect(values.getByText('CHF 553.50')).toBeVisible();
		await checkPage(page);
	});

	await test.step('discreet mode hides counts and money', async () => {
		await button('Diskretmodus').click();
		await expect(values.getByText('Werte im Diskretmodus verborgen.')).toBeVisible();
		await expect(page.getByText(/CHF/)).toHaveCount(0);
		await expect(link('Zubehör zuordnen')).toBeVisible();
		await expect(stock.getByText('••• Schuss · Schachteln: •••')).toHaveCount(2);
		await checkPage(page);
		await button('Diskretmodus').click();
		await expect(values.getByText('CHF 553.50')).toBeVisible();
	});

	await test.step('the task leads to the free accessories', async () => {
		await link('Zubehör zuordnen (1)').click();
		await expect(heading('Inventar')).toBeVisible();
		await expect(page.getByText('Demo Magazin')).toBeVisible();
		await expect(page.getByText('Demo P17')).toHaveCount(0);
	});
});
