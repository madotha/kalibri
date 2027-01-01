import { call, checkPage, expect, initialPassword, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// The statistics page (M4.1), on a phone: reached from the start page; cost per session and per shot, the shots per
// calibre and month, the price per round of each purchase and the reach of the stock. Every chart is an image with a
// description and has its values as a table (the text alternative); discreet mode hides all of it. Needs a database
// that was just created; the first run and the data go through the API. The numbers, their rules and the access of
// another account are tested on the API (tests/server/statistics.rs) and in the calc vectors.

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: nine plovers chart the dunes';

test('statistics: charts with their tables, discreet mode', async ({ page }) => {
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
	const region = (name: string) => page.getByRole('region', { name, exact: true });

	// The browser's day: the page asks for the 12 months up to it.
	const today = await page.evaluate(() => {
		const now = new Date();
		const pad = (n: number) => String(n).padStart(2, '0');
		return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
	});

	await test.step('an empty inventory', async () => {
		await page.goto('/');
		await page.getByRole('link', { name: 'Statistik', exact: true }).click();
		await expect(heading('Statistik')).toBeVisible();
		await expect(page.getByText('Keine Schiessen in diesem Zeitraum.')).toBeVisible();
		await expect(page.getByText('Keine Schüsse in diesem Zeitraum.')).toBeVisible();
		await expect(page.getByText('Noch keine Käufe mit Preis.')).toBeVisible();
		await checkPage(page);
	});

	await test.step('a session and two purchases', async () => {
		const lists = await call<{
			categories: { id: string; name: string }[];
			calibres: { id: string; name: string }[];
		}>(page, 'GET', '/api/v1/lists');
		const brand = await call<{ id: string }>(page, 'POST', '/api/v1/lists/manufacturers', {
			name: 'Demo Patronen'
		});
		const fmj = await call<{ id: string }>(page, 'POST', '/api/v1/ammo/types', {
			category_id: lists.categories.find((c) => c.name === 'Pistolenpatrone')?.id,
			calibre_id: lists.calibres.find((c) => c.name === '9mm Luger')?.id,
			manufacturer_id: brand.id,
			name: 'FMJ'
		});
		for (const [date, boxes, price] of [
			['2026-01-10', 2, 1_425],
			['2026-06-01', 1, 1_550]
		] as const)
			await call(page, 'POST', '/api/v1/ammo/purchases', {
				date,
				lines: [{ ammo_type_id: fmj.id, boxes, rounds_per_box: 50, price: { per_box: price } }]
			});
		// 48 shots and 2 defective rounds: the first box, 14.25 for 48 shots.
		await call(page, 'POST', '/api/v1/range-sessions', {
			date: today,
			lines: [{ ammo_type_id: fmj.id, shots: 48, defective: 2 }]
		});
		await page.reload();
	});

	await test.step('cost per session and per shot', async () => {
		const cost = region('Kosten');
		await expect(cost.getByText('CHF 0.297', { exact: true })).toBeVisible();
		await expect(cost.getByRole('link')).toContainText(
			'48 Schuss · 2 defekt · CHF 14.25 · CHF 0.297 pro Schuss'
		);
		const chart = cost.getByRole('img', {
			name: /^Kosten pro Monat, total CHF 14\.25\. Am meisten im /
		});
		await expect(chart).toBeVisible();
		await cost.getByText('Werte als Tabelle').click();
		const rows = cost.getByRole('table').getByRole('row');
		// A header and every month of the period.
		await expect(rows).toHaveCount(13);
		await expect(rows.last()).toContainText('CHF 14.25');
	});

	await test.step('shots per calibre and month', async () => {
		const shots = region('Schuss pro Kaliber und Monat');
		await expect(shots.getByRole('heading', { name: '9mm Luger · 48 Schuss' })).toBeVisible();
		await expect(
			shots.getByRole('img', { name: /^Schuss pro Monat, 9mm Luger, total 48\./ })
		).toBeVisible();
		await shots.getByText('Werte als Tabelle').click();
		await expect(shots.getByRole('table').getByRole('row').last()).toContainText('48');
	});

	await test.step('the price per round of each purchase', async () => {
		const prices = region('Preis pro Schuss je Produkt');
		await expect(prices.getByRole('combobox', { name: 'Produkt', exact: true })).toHaveValue(/.+/);
		await expect(
			prices.getByRole('img', {
				name: '2 Käufe, von CHF 0.285 am 10.01.2026 bis CHF 0.310 am 01.06.2026.'
			})
		).toBeVisible();
		await prices.getByText('Werte als Tabelle').click();
		const rows = prices.getByRole('table').getByRole('row');
		await expect(rows).toHaveCount(3);
		await expect(rows.nth(1)).toContainText('10.01.2026');
		await expect(rows.nth(1)).toContainText('100');
		await expect(rows.nth(2)).toContainText('CHF 0.310');
	});

	await test.step('the reach of the stock', async () => {
		// 100 rounds left, 50 used in 12 months: 4 a month on average, 24 months.
		const reach = region('Reichweite des Bestands');
		await expect(reach.getByText('100 Schuss an Lager · Ø 4 pro Monat')).toBeVisible();
		await expect(reach.getByText('über 2 Jahre')).toBeVisible();
		await checkPage(page);
	});

	await test.step('a year', async () => {
		await page
			.getByRole('combobox', { name: 'Zeitraum', exact: true })
			.selectOption(today.slice(0, 4));
		await expect(
			page.getByText(`01.01.${today.slice(0, 4)} bis 31.12.${today.slice(0, 4)}`)
		).toBeVisible();
		await expect(region('Kosten').getByRole('link')).toContainText('CHF 14.25');
	});

	await test.step('discreet mode hides it', async () => {
		await button('Diskretmodus').click();
		await expect(page.getByText('Statistik im Diskretmodus verborgen.')).toBeVisible();
		await expect(page.getByText(/CHF/)).toHaveCount(0);
		await expect(page.getByRole('img')).toHaveCount(0);
		await checkPage(page);
		await button('Diskretmodus').click();
		await expect(region('Kosten')).toBeVisible();
	});
});
