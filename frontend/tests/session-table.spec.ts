import { call, checkPage, expect, initialPassword, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// Schiessen on the desktop (M2.4): a long session typed into the table without the mouse, saved once; the keys for
// the boxes, "ungefähr", defective rounds and removing a row; "Speichern und nächstes Schiessen". Needs a database that was just
// created; the first run and the master data go through the API. The keys themselves are tested in
// src/lib/ui/grid.test.ts, the typed date in src/lib/number.test.ts, booking and the access rules on the API.

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: four otters guard the weir';

interface Named {
	id: string;
	name: string;
}

interface Saved {
	id: string;
	date: string;
	place_id: string | null;
	lines: {
		item_id: string | null;
		ammo_type_id: string | null;
		shots: number;
		defective: number;
		defect_cause: string | null;
		approximate: boolean;
		note: string | null;
		chosen_boxes: { rounds: number }[] | null;
	}[];
}

// The phone has cards (sessions.spec.ts).
test.skip(({ isMobile }) => isMobile, 'the table is the layout of a wide window');

test('twenty lines typed with the keyboard alone', async ({ page }) => {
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
	const brand = await call<Named>(page, 'POST', '/api/v1/lists/manufacturers', {
		name: 'Demo Marke'
	});
	await call(page, 'POST', '/api/v1/lists/places', { name: 'Demo Schiessstand' });
	const weapon = async (model: string) =>
		(
			await call<{ id: string }>(page, 'POST', '/api/v1/items', {
				category_id: firearm,
				model,
				calibre_ids: [nine],
				ownership: 'own'
			})
		).id;
	const first = await weapon('Demo Pistole Eins');
	const second = await weapon('Demo Pistole Zwei');
	const range = (
		await call<{ id: string }>(page, 'POST', '/api/v1/ammo/types', {
			category_id: idOf(lists.categories, 'Pistolenpatrone'),
			calibre_id: nine,
			manufacturer_id: brand.id,
			name: 'Range 124'
		})
	).id;
	await call(page, 'POST', '/api/v1/ammo/purchases', {
		date: '2026-01-10',
		lines: [{ ammo_type_id: range, boxes: 10, rounds_per_box: 50, price: { per_box: 2000 } }]
	});

	let posts = 0;
	page.on('request', (request) => {
		if (request.method() === 'POST' && request.url().endsWith('/api/v1/range-sessions')) posts += 1;
	});

	const keys = page.keyboard;
	const press = async (...names: string[]) => {
		for (const name of names) await keys.press(name);
	};
	const grid = page.getByRole('grid', { name: 'Zeilen' });
	const row = (number: number) => grid.getByRole('row', { name: `Zeile ${number}`, exact: true });
	const weaponOf = (number: number) =>
		row(number).getByRole('combobox', { name: 'Waffe', exact: true });
	const ammoOf = (number: number) =>
		row(number).getByRole('combobox', { name: 'Munition', exact: true });
	const shotsOf = (number: number) =>
		row(number).getByRole('textbox', { name: 'Schuss', exact: true });
	const noteOf = (number: number) =>
		row(number).getByRole('textbox', { name: 'Bemerkung zur Zeile', exact: true });
	const date = page.getByRole('textbox', { name: 'Datum', exact: true });
	const place = page.getByRole('combobox', { name: 'Ort', exact: true });
	const sessions = () => call<{ id: string }[]>(page, 'GET', '/api/v1/range-sessions');

	await test.step('date and place in one row, then twenty lines', async () => {
		await page.goto('/sessions/new');
		await expect(date).toBeFocused();
		await checkPage(page);
		await date.focus();
		await date.selectText();
		await keys.type('26.12.');
		await press('Tab');
		await expect(place).toBeFocused();
		await keys.type('schiess');
		await press('Tab');
		await expect(place).toHaveValue('Demo Schiessstand');
		// Anlage, "Ort leeren".
		await press('Tab', 'Tab');
		await expect(weaponOf(1)).toBeFocused();

		// Weapon and ammunition from a few letters; Tab takes the match and moves on.
		await keys.type('eins');
		await press('Tab');
		await expect(ammoOf(1)).toBeFocused();
		await keys.type('range');
		await press('Tab');
		await expect(shotsOf(1)).toBeFocused();
		await keys.type('10');
		await press('Tab');
		await keys.type('erste Serie');
		await press('Enter');

		for (let number = 2; number <= 20; number++) {
			// The new row starts with the weapon of the row above.
			await expect(weaponOf(number)).toBeFocused();
			await expect(weaponOf(number)).toHaveValue(/Demo Pistole/);
			if (number === 11) await keys.type('zwei');
			await press('Tab');
			await keys.type('range');
			await press('Tab');
			await keys.type(String(number));
			if (number < 20) await press('Enter');
		}
		await expect(shotsOf(20)).toHaveValue('20');
		await expect(row(20).getByText(/^Aus: #/)).toBeVisible();
		await expect(page.getByText(/^Total: 219 Schuss/)).toBeVisible();
		await checkPage(page);
		// No label breaks inside its word: every button of a row is one line high.
		await page.setViewportSize({ width: 1200, height: 800 });
		const heights = await row(1)
			.getByRole('button')
			.evaluateAll((buttons) => buttons.map((button) => button.getBoundingClientRect().height));
		for (const height of heights) expect(height).toBeLessThanOrEqual(46);
	});

	await test.step('arrows, "ungefähr", the boxes and removing a row', async () => {
		await press('ArrowUp');
		await expect(shotsOf(19)).toBeFocused();
		// All is marked after moving in: left goes to the ammunition.
		await press('ArrowLeft');
		await expect(ammoOf(19)).toBeFocused();
		await press('ArrowRight', 'ArrowRight');
		await expect(noteOf(19)).toBeFocused();
		await press('Alt+KeyC');
		await expect(
			row(19).getByRole('button', { name: 'ca. (ungefähr), Zeile 19', exact: true })
		).toHaveAttribute('aria-pressed', 'true');

		await press('Alt+KeyS');
		const boxes = grid.getByRole('group', { name: 'Zeile 19: Schachteln wählen' });
		const fifth = boxes.getByRole('textbox', { name: 'Aus Schachtel #10', exact: true });
		await expect(boxes.getByRole('textbox').first()).toBeFocused();
		await fifth.focus();
		await keys.type('19');
		await expect(boxes.getByText('Gewählt: 19 von 19 Schuss')).toBeVisible();
		await checkPage(page);
		// Enter below a row neither saves nor adds; Escape closes.
		await press('Enter', 'Escape');
		await expect(boxes).toBeHidden();
		await expect(shotsOf(19)).toBeFocused();

		// Alt+V: one dud in the last row, with its cause after the note.
		await press('ArrowDown', 'Alt+KeyV');
		await expect(row(20).getByRole('textbox', { name: 'Defekt', exact: true })).toBeFocused();
		await keys.type('1');
		await press('Tab', 'Tab');
		await expect(
			row(20).getByRole('textbox', { name: 'Ursache (optional)', exact: true })
		).toBeFocused();
		await keys.type('Zündversager');
		await expect(page.getByText(/^Total: 219 Schuss · CHF\s88\.00 · 1 defekt/)).toBeVisible();
		await checkPage(page);

		// Enter in the last row, then that row is removed again.
		await press('Enter');
		await expect(weaponOf(21)).toBeFocused();
		await press('Alt+Shift+Delete');
		await expect(row(21)).toBeHidden();
		await expect(weaponOf(20)).toBeFocused();

		// An open list takes the arrows; the grid keeps still.
		await press('Alt+ArrowDown');
		await expect(row(20).getByRole('option').first()).toBeVisible();
		await checkPage(page);
		await press('Escape');
		expect(await sessions()).toHaveLength(0);
	});

	await test.step('saved once', async () => {
		// One row more with only the weapon carried over: it is not a line.
		await press('ArrowRight', 'ArrowRight', 'Enter');
		await expect(weaponOf(21)).toBeFocused();
		await press('Control+Enter');
		await expect(page.getByText(/^20 Zeilen, 219 Schuss, CHF\s88\.00 gebucht$/)).toBeVisible();
		expect(posts).toBe(1);
		const [only, ...more] = await sessions();
		expect(more).toHaveLength(0);
		const saved = await call<Saved>(page, 'GET', `/api/v1/range-sessions/${only.id}`);
		expect(saved.date).toMatch(/-12-26$/);
		expect(saved.place_id).not.toBeNull();
		expect(saved.lines.map((l) => l.shots)).toEqual([
			10,
			...Array.from({ length: 19 }, (_, i) => i + 2)
		]);
		expect(saved.lines.map((l) => l.item_id)).toEqual([
			...Array<string>(10).fill(first),
			...Array<string>(10).fill(second)
		]);
		expect(saved.lines.every((l) => l.ammo_type_id === range)).toBe(true);
		expect(saved.lines[0].note).toBe('erste Serie');
		expect(saved.lines[18].approximate).toBe(true);
		expect(saved.lines[18].chosen_boxes).toMatchObject([{ rounds: 19 }]);
		expect([saved.lines[19].defective, saved.lines[19].defect_cause]).toEqual([1, 'Zündversager']);
	});

	await test.step('save and on to the next session', async () => {
		await page.goto('/sessions/new');
		await expect(date).toBeFocused();
		await keys.type('27.12.');
		// Place (the last one is filled in), Anlage, "Ort leeren", "Wie letztes Mal".
		await press('Tab', 'Tab', 'Tab', 'Tab', 'Tab');
		await expect(weaponOf(1)).toBeFocused();
		await press('Tab');
		await keys.type('range');
		await press('Tab');
		await keys.type('5');
		await press('Control+Shift+Enter');

		await expect(page.getByText(/^1 Zeile, 5 Schuss, CHF\s2\.00 gebucht$/)).toBeVisible();
		await expect(date).toBeFocused();
		await expect(date).toHaveValue(/^27\.12\./);
		await expect(place).toHaveValue('Demo Schiessstand');
		await expect(shotsOf(1)).toHaveValue('');
		await expect(ammoOf(1)).toHaveValue('');
		await press('ArrowUp');
		await expect(date).toHaveValue(/^28\.12\./);
		await checkPage(page);
		expect(await sessions()).toHaveLength(2);
		expect(posts).toBe(2);
	});
});
