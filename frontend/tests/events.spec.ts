import { call, checkPage, expect, initialPassword, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// Events on the phone (M3.3): a new event, one participant's shots, the result, finalising with the text shown when
// the clipboard is not there, and the trash. Needs a database that was just created. The desktop's matrix and the
// reference numbers are in event-table.spec.ts.

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: four otters guard the weir';

interface Named {
	id: string;
	name: string;
}

test.skip(({ isMobile }) => !isMobile, 'cards are the layout of a narrow window');

test('an event on the phone', async ({ page }) => {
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

	const lists = await call<{ categories: Named[]; calibres: Named[] }>(
		page,
		'GET',
		'/api/v1/lists'
	);
	const idOf = (entries: Named[], name: string) =>
		(entries.find((e) => e.name === name) as Named).id;
	const nine = idOf(lists.calibres, '9mm Luger');
	const brand = await call<Named>(page, 'POST', '/api/v1/lists/manufacturers', {
		name: 'Demo Marke'
	});
	await call(page, 'POST', '/api/v1/items', {
		category_id: idOf(lists.categories, 'Schusswaffe'),
		model: 'Demo Pistole',
		calibre_ids: [nine],
		ownership: 'own',
		prep_rate_rappen: 1500
	});
	const ammo = await call<Named>(page, 'POST', '/api/v1/ammo/types', {
		category_id: idOf(lists.categories, 'Pistolenpatrone'),
		calibre_id: nine,
		manufacturer_id: brand.id,
		name: 'Range 124'
	});
	// A box without price: its field on the event's page.
	await call(page, 'POST', '/api/v1/ammo/purchases', {
		date: '2026-01-10',
		lines: [{ ammo_type_id: ammo.id, boxes: 1, rounds_per_box: 50 }]
	});

	await test.step('a new event', async () => {
		await page.goto('/');
		await page.getByRole('link', { name: 'Anlässe' }).click();
		await expect(page.getByText('Noch kein Anlass erfasst.')).toBeVisible();
		await page.getByRole('link', { name: 'Neuer Anlass' }).click();
		await page.getByRole('textbox', { name: 'Name des Anlasses' }).fill('Demo Abend');
		const person = page.getByRole('combobox', { name: 'Teilnehmer hinzufügen' });
		await person.fill('Alex');
		await page.getByRole('option', { name: 'Neu anlegen: «Alex»' }).click();
		await checkPage(page);
		await page.getByRole('button', { name: 'Anlass anlegen' }).click();
		await expect(page.getByRole('heading', { name: 'Demo Abend', level: 1 })).toBeVisible();
		await checkPage(page);
	});

	await test.step('one participant’s shots', async () => {
		await page.getByRole('button', { name: 'Schiessen erfassen' }).click();
		const card = page.getByRole('region', { name: 'Zeile 1' });
		await card.getByRole('combobox', { name: 'Waffe' }).click();
		await card.getByRole('option', { name: /Demo Pistole/ }).click();
		await card.getByRole('combobox', { name: 'Munition' }).click();
		await card.getByRole('option', { name: /Range 124/ }).click();
		await card.getByRole('textbox', { name: 'Alex: Schuss' }).fill('12');
		await expect(card.getByText(/^Aus: #/)).toBeVisible();
		await checkPage(page);
		await page.getByRole('button', { name: 'Speichern' }).click();
	});

	const alex = page.getByRole('region', { name: 'Alex' });

	await test.step('the result, with a price for the box', async () => {
		await expect(alex.getByText('12 Schuss')).toBeVisible();
		await page.getByRole('textbox', { name: /^Preis der Schachtel/ }).fill('25');
		await expect(alex.getByRole('definition').last()).toHaveText('CHF 21.00');
		await page.getByRole('button', { name: 'Speichern' }).click();
		await expect(page.getByText('Anlass gespeichert.')).toBeVisible();
		await expect(alex.getByRole('definition').last()).toHaveText('CHF 21.00');
		await expect(page.getByText('Kontrollsumme: CHF 0.00')).toBeVisible();
		await checkPage(page);
		// An amount never breaks, on the narrowest phone and a common one. Loaded directly: the order of the style
		// sheets differs from the one after a navigation inside the app.
		await page.reload();
		await expect(alex.getByRole('definition').last()).toHaveText('CHF 21.00');
		for (const width of [390, 360]) {
			await page.setViewportSize({ width, height: 640 });
			const lines = await alex.getByRole('definition').evaluateAll((amounts) =>
				amounts.map((amount) => {
					const text = document.createRange();
					text.selectNodeContents(amount);
					return new Set([...text.getClientRects()].map((box) => Math.round(box.bottom))).size;
				})
			);
			expect(lines, `lines per amount at ${width} px`).toEqual(lines.map(() => 1));
		}
	});

	await test.step('finalised; without a clipboard the text is shown', async () => {
		await page.getByRole('button', { name: 'Abschliessen', exact: true }).click();
		await page.getByRole('alert').getByRole('button', { name: 'Abschliessen' }).click();
		await expect(page.getByText('offen: 1 von 1')).toBeVisible();
		await page.evaluate(() => {
			navigator.clipboard.writeText = () => Promise.reject(new Error('no clipboard'));
		});
		await page.getByRole('button', { name: 'Text kopieren: Alex' }).click();
		await expect(page.getByRole('textbox', { name: /^Kopieren ging nicht/ })).toHaveValue(
			/Alex: 12 Schuss\n[\s\S]*Total +CHF 21\.00$/
		);
		await checkPage(page);
		await page.goto('/events');
		await expect(page.getByText('offen: 1 von 1')).toBeVisible();
		await checkPage(page);
		await page.goto('/');
		await expect(page.getByRole('link', { name: /Demo Abend.*offen 1 von 1/ })).toBeVisible();
	});

	await test.step('a draft goes to the trash and comes back', async () => {
		await page.goto('/events/new');
		await page.getByRole('textbox', { name: 'Name des Anlasses' }).fill('Demo Irrtum');
		await page.getByRole('button', { name: 'Anlass anlegen' }).click();
		await page.getByRole('button', { name: 'Anlass löschen' }).click();
		await page.getByRole('alert').getByRole('button', { name: 'Anlass löschen' }).click();
		await expect(page.getByRole('heading', { name: 'Anlässe', level: 1 })).toBeVisible();
		await expect(page.getByText('Demo Irrtum')).toBeHidden();
		await page.goto('/trash');
		await page.getByRole('button', { name: /^Demo Irrtum vom .* wiederherstellen$/ }).click();
		await expect(page.getByText('Wiederhergestellt')).toBeVisible();
		await page.goto('/events');
		await expect(page.getByText('Demo Irrtum')).toBeVisible();
	});
});
