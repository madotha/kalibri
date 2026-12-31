import { call, checkPage, expect, initialPassword, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// An event on the desktop (M3.3): the reference event of data-model 7.3 entered with the keyboard gives the reference
// totals and the text to copy. Needs a database that was just created; the first run and the master data go through
// the API. The rules of the settlement are tested in calc, the request and the text in src/lib/events.

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: four otters guard the weir';

interface Named {
	id: string;
	name: string;
}

// The phone has cards (events.spec.ts).
test.skip(({ isMobile }) => isMobile, 'the matrix is the layout of a wide window');

test('the reference event, typed with the keyboard', async ({ page, context }) => {
	await context.grantPermissions(['clipboard-read', 'clipboard-write']);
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

	// Invented master data: five weapons, six products with one box each, a facility with its rate.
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
	const nine = idOf(lists.calibres, '9mm Luger');
	const brand = await call<Named>(page, 'POST', '/api/v1/lists/manufacturers', {
		name: 'Demo Marke'
	});
	const place = await call<Named>(page, 'POST', '/api/v1/lists/places', {
		name: 'Demo Schiessstand'
	});
	await call(page, 'POST', '/api/v1/lists/facilities', {
		place_id: place.id,
		name: 'Demo Halle',
		rate_rappen: 12000
	});
	for (let number = 1; number <= 5; number++) {
		await call(page, 'POST', '/api/v1/items', {
			category_id: idOf(lists.categories, 'Schusswaffe'),
			model: `Demo Waffe ${number}`,
			calibre_ids: [nine],
			ownership: 'own',
			prep_rate_rappen: 1500
		});
	}
	const boxes = [
		[20, 3160],
		[50, 1250],
		[50, 3000],
		[50, 2500],
		[50, 2625],
		[50, 2625]
	];
	for (const [index, [size, price]] of boxes.entries()) {
		const type = await call<Named>(page, 'POST', '/api/v1/ammo/types', {
			category_id: idOf(lists.categories, 'Pistolenpatrone'),
			calibre_id: nine,
			manufacturer_id: brand.id,
			name: `Last ${index + 1}`
		});
		await call(page, 'POST', '/api/v1/ammo/purchases', {
			date: '2026-01-10',
			lines: [{ ammo_type_id: type.id, boxes: 1, rounds_per_box: size, price: { per_box: price } }]
		});
	}

	const keys = page.keyboard;
	const type = async (field: ReturnType<typeof page.getByRole>, text: string) => {
		await field.focus();
		await field.selectText();
		await keys.type(text);
	};

	await test.step('the event and its participants', async () => {
		await page.goto('/events/new');
		const name = page.getByRole('textbox', { name: 'Name des Anlasses', exact: true });
		await type(name, 'Demo Anlass');
		await type(page.getByRole('textbox', { name: 'Datum', exact: true }), '12.09.2026');
		await keys.press('Tab');
		await expect(page.getByRole('combobox', { name: 'Ort', exact: true })).toBeFocused();
		await keys.type('schiess');
		await keys.press('Tab');
		const facility = page.getByRole('combobox', { name: 'Anlage', exact: true });
		await expect(facility).toBeFocused();
		await keys.type('halle');
		await keys.press('Tab');
		const person = page.getByRole('combobox', { name: 'Teilnehmer hinzufügen', exact: true });
		await person.focus();
		for (const added of ['Alex', 'Kim', 'Sam']) {
			await keys.type(added);
			await keys.press('Enter');
			await expect(
				page.getByRole('list', { name: 'Teilnehmer' }).getByText(added, { exact: true })
			).toBeVisible();
		}
		await checkPage(page);
		await page.getByRole('button', { name: 'Anlass anlegen' }).focus();
		await keys.press('Enter');
		await expect(page.getByRole('heading', { name: 'Demo Anlass', level: 1 })).toBeVisible();
	});

	await test.step('the shots in the matrix', async () => {
		await page.getByRole('button', { name: 'Schiessen erfassen' }).focus();
		await keys.press('Enter');
		const grid = page.getByRole('grid', { name: 'Schüsse je Teilnehmer' });
		const row = (number: number) => grid.getByRole('row', { name: `Zeile ${number}`, exact: true });
		// Weapon, then the shots of Ich, Alex and Kim; Sam does not shoot.
		const rows: [number, string, string, string][] = [
			[1, '8', '8', ''],
			[2, '10', '10', '10'],
			[3, '5', '5', '5'],
			[4, '5', '3', '2'],
			[5, '40', '10', ''],
			[5, '', '20', '20']
		];
		await row(1).getByRole('combobox', { name: 'Waffe', exact: true }).focus();
		for (const [index, [weapon, ...shots]] of rows.entries()) {
			await expect(
				row(index + 1).getByRole('combobox', { name: 'Waffe', exact: true })
			).toBeFocused();
			await keys.type(`waffe ${weapon}`);
			await keys.press('Tab');
			await keys.type(`last ${index + 1}`);
			await keys.press('Tab');
			for (const [column, typed] of shots.entries()) {
				if (typed) await keys.type(typed);
				if (column < shots.length - 1) await keys.press('Tab');
			}
			if (index < rows.length - 1) await keys.press('Enter');
		}
		await expect(page.getByText('Ich: 68 · Alex: 56 · Kim: 37 · Sam: 0')).toBeVisible();
		await checkPage(page);
		await keys.press('Control+Enter');
		await expect(page.getByRole('heading', { name: 'Abrechnung' })).toBeVisible();
	});

	const table = page.getByRole('table', { name: 'Abrechnung' });
	const totals = table.locator('tfoot td');

	await test.step('rent for an hour and a half, evenly among three', async () => {
		const rent = page.getByRole('group', { name: 'Standmiete', exact: true });
		await type(rent.getByRole('textbox', { name: 'Menge' }), '1.5');
		await rent.getByRole('combobox', { name: 'Aufteilung' }).focus();
		await keys.press('ArrowDown');
		await rent.getByRole('checkbox', { name: 'Sam' }).focus();
		await keys.press('Space');
		// The preview, before anything is saved.
		await expect(page.getByText('Vorschau: noch nicht gespeichert.')).toBeVisible();
		const expected = ['CHF 349.03', 'CHF 133.32', 'CHF 121.48', 'CHF 94.23', 'CHF 0.00'];
		await expect(totals).toHaveText(expected);
		await keys.press('Control+Enter');
		await expect(page.getByText('Anlass gespeichert.')).toBeVisible();
		await expect(totals).toHaveText(expected);
		await expect(page.getByText('Kontrollsumme: CHF 0.00')).toBeVisible();
		await checkPage(page);
	});

	await test.step('finalised, copied and paid', async () => {
		await page.getByRole('button', { name: 'Abschliessen', exact: true }).focus();
		await keys.press('Enter');
		await page
			.getByRole('alert')
			.getByRole('button', { name: 'Abschliessen', exact: true })
			.focus();
		await keys.press('Enter');
		await expect(page.getByText('offen: 2 von 2')).toBeVisible();
		await expect(totals).toHaveText([
			'CHF 349.03',
			'CHF 133.32',
			'CHF 121.48',
			'CHF 94.23',
			'CHF 0.00'
		]);

		await page.getByRole('button', { name: 'Text kopieren: Alex' }).focus();
		await keys.press('Enter');
		await expect(page.getByText('Text für Alex kopiert.')).toBeVisible();
		expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
			[
				'Demo Anlass 12.09.2026, Demo Schiessstand · Demo Halle',
				'Alex: 56 Schuss',
				'Munition            CHF  35.39',
				'Standmiete          CHF  60.00',
				'Material/Reinigung  CHF  26.09',
				'Total               CHF 121.48'
			].join('\n')
		);

		await page.getByRole('checkbox', { name: 'Alex: bezahlt' }).focus();
		await keys.press('Space');
		await expect(page.getByText('offen: 1 von 2')).toBeVisible();
		await checkPage(page);
	});
});
