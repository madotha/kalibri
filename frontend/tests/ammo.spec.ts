import { call, checkPage, expect, initialPassword, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// Munition on a phone (M1.9): ten boxes bought through the form and their numbers read, one marked as used, the stock
// view, a second purchase with the keyboard alone from a draft that survived a reload, a stock count that books an
// adjustment (and one that meets a change made elsewhere), booking out, a taken number, and the trash with its undo.
// Needs a database that was just created; the first run goes through the API. Numbering, the ledger and the access
// rules are tested on the API (tests/server/ammo.rs).

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: four otters guard the weir';

test('ammunition: buy ten boxes, count the stock, book out', async ({ page, guard }) => {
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

	const combo = (name: string) => page.getByRole('combobox', { name, exact: true });
	const option = (name: string) => page.getByRole('option', { name, exact: true });
	const button = (name: string) => page.getByRole('button', { name, exact: true });
	const field = (name: string) => page.getByRole('textbox', { name, exact: true });
	const link = (name: string) => page.getByRole('link', { name, exact: true });
	const heading = (name: string) => page.getByRole('heading', { name, exact: true });
	const pick = async (label: string, typed: string, choice: string) => {
		await combo(label).fill(typed);
		await option(choice).click();
		await expect(combo(label)).toHaveAttribute('aria-expanded', 'false');
	};
	const product = 'Demo Patronen Range 124';
	const option124 = `${product} · 9mm Luger`;

	await test.step('the empty stock, and a new product from the purchase form', async () => {
		await page.goto('/');
		await link('Munition').click();
		await expect(page.getByText(/^Noch keine Munition/)).toBeVisible();
		await checkPage(page);
		await link('Kauf erfassen').click();
		await expect(combo('Produkt')).toBeVisible();
		await checkPage(page);
		await button('Neues Produkt').click();
		await expect(heading('Neues Produkt')).toBeVisible();
		await pick('Art', 'Pistole', 'Pistolenpatrone');
		await pick('Kaliber', '9mm Lu', '9mm Luger');
		await pick('Marke', 'Demo Patronen', 'Neu anlegen: «Demo Patronen»');
		await field('Beschreibung').fill('Range 124');
		await field('Stück pro Schachtel (optional)').fill('50');
		await checkPage(page);
		await button('Produkt speichern').click();
		await expect(combo('Produkt')).toHaveValue(option124);
		await expect(field('Stück pro Schachtel')).toHaveValue('50');
		await expect(page.getByText('Nächste Nummer: #1', { exact: true })).toBeVisible();
	});

	await test.step('ten boxes and their numbers', async () => {
		await field('Anzahl Schachteln').fill('9');
		await button('Anzahl Schachteln erhöhen').click();
		await expect(page.getByText('Nummern: #1 bis #10')).toBeVisible();
		await field('Preis (optional)').fill('14,25');
		await expect(
			page.getByText('Pro Schachtel CHF 14.25 · pro Schuss CHF 0.285 · Total CHF 142.50')
		).toBeVisible();
		await pick('Kaufort (optional)', 'Demo Laden', 'Neu anlegen: «Demo Laden»');
		await checkPage(page);
		await button('10 Schachteln speichern').click();
		await expect(heading('Kauf')).toBeVisible();
		for (let number = 1; number <= 10; number++) {
			await expect(page.getByRole('button', { name: `#${number} 50 von 50` })).toBeVisible();
		}
		await expect(page.getByText('CHF 142.50')).toBeVisible();
		await checkPage(page);
	});

	await test.step('one box was used already', async () => {
		await page.getByRole('button', { name: '#3 50 von 50' }).click();
		await field('Schon verschossen').fill('20');
		await checkPage(page);
		await button('Speichern').click();
		await expect(page.getByRole('button', { name: '#3 30 von 50' })).toBeFocused();
	});

	await test.step('the stock by calibre, product and box, oldest and open ones marked', async () => {
		await link('Fertig').click();
		await expect(heading('9mm Luger')).toBeVisible();
		await expect(page.getByText('480 Schuss · Schachteln: 10 · CHF 136.80')).toBeVisible();
		await expect(link('#3 30 von 50 angebrochen')).toBeVisible();
		await expect(link('#1 50 von 50 älteste')).toBeVisible();
		await checkPage(page);
		await button('Diskretmodus').click();
		await expect(page.getByText('CHF 136.80')).toHaveCount(0);
		await button('Diskretmodus').click();
		await expect(page.getByText('CHF 136.80')).toBeVisible();
	});

	await test.step('a minimum stock set from the stock view marks the calibre', async () => {
		await link('Mindestbestand: 9mm Luger').click();
		await field('Wenig Bestand unter (optional)').fill('600');
		await checkPage(page);
		await button('Speichern').click();
		await expect(page.getByRole('status').filter({ hasText: 'Gespeichert' })).toBeVisible();
		// "Zurück" leads to where the list was opened from.
		await link('Zurück').click();
		await expect(page.getByText('Wenig Bestand · unter 600')).toBeVisible();
		await checkPage(page);
	});

	await test.step('a draft survives a reload; saved with the keyboard alone', async () => {
		await link('Kauf erfassen').click();
		// The last vendor is there.
		await expect(combo('Kaufort (optional)')).toHaveValue('Demo Laden');
		await combo('Produkt').focus();
		await page.keyboard.type('9mm range');
		await page.keyboard.press('Enter');
		await expect(combo('Produkt')).toHaveValue(option124);
		await field('Anzahl Schachteln').focus();
		await page.keyboard.press('ControlOrMeta+a');
		await page.keyboard.type('2');
		await expect(page.getByText('Nummern: #11 bis #12')).toBeVisible();
		await page.reload();
		await expect(field('Anzahl Schachteln')).toHaveValue('2');
		// The price of the last purchase.
		await expect(field('Preis (optional)')).toHaveValue('14.25');
		await field('Preis (optional)').press('Enter');
		await expect(page.getByRole('button', { name: '#12 50 von 50' })).toBeVisible();
	});

	await test.step('a stock count books an adjustment', async () => {
		await link('Zurück zur Munition').click();
		await link(product).click();
		await expect(heading(product)).toBeVisible();
		await checkPage(page);
		await link('Inventur').click();
		await field('Schachtel #1').fill('30');
		await checkPage(page);
		await button('Inventur speichern').click();
		await expect(heading(product)).toBeVisible();
		await expect(page.getByText('560 Schuss · Schachteln: 12')).toBeVisible();
		await link('#1 30 von 50 angebrochen älteste').click();
		await expect(heading('Schachtel #1')).toBeVisible();
		await expect(
			page.getByRole('listitem').filter({ hasText: 'Korrektur (Inventur)' })
		).toContainText('−20');
		await checkPage(page);
	});

	await test.step('a count of a box that changed meanwhile books nothing until saved again', async () => {
		await link(`${product} · 9mm Luger`).click();
		await link('Inventur').click();
		await field('Schachtel #2').fill('40');
		const boxes = await call<{ id: string; box_no: number }[]>(page, 'GET', '/api/v1/ammo/boxes');
		const second = boxes.find((box) => box.box_no === 2)?.id;
		await call(page, 'POST', `/api/v1/ammo/boxes/${second}/movements`, {
			reason: 'lost',
			rounds: -5
		});
		guard.allowFailedLoad(/^\/api\/v1\/ammo\/types\/[^/]+\/stock-count$/);
		await button('Inventur speichern').click();
		await expect(page.getByText(/^Der Bestand hat sich inzwischen geändert/)).toBeVisible();
		await expect(page.getByText('Gespeichert: 45 von 50')).toBeVisible();
		await expect(field('Schachtel #2')).toHaveValue('40');
		await button('Inventur speichern').click();
		await expect(page.getByText('550 Schuss · Schachteln: 12')).toBeVisible();
	});

	await test.step('booking out, a taken number, the trash and its undo', async () => {
		await link('#4 50 von 50').click();
		await button('Abbuchen').click();
		await page.getByRole('radio', { name: 'Defekt' }).check();
		await field('Anzahl Schuss').fill('51');
		guard.allowFailedLoad(/^\/api\/v1\/ammo\/boxes\/[^/]+(\/movements)?$/);
		await button('Buchen').click();
		await expect(page.getByText('So viel liegt nicht in der Schachtel')).toBeVisible();
		await field('Anzahl Schuss').fill('2');
		await checkPage(page);
		await button('Buchen').click();
		await expect(page.getByText('48 von 50')).toBeVisible();

		await button('Bearbeiten').click();
		await field('Inventarnummer').fill('5');
		await button('Speichern').click();
		await expect(page.getByText('Diese Nummer hat das Produkt schon vergeben:')).toBeVisible();
		await expect(link('Schachtel #5 ansehen')).toBeVisible();
		await checkPage(page);
		await button('Abbrechen').click();

		await button('Löschen').click();
		await button('In den Papierkorb').click();
		await expect(page.getByText('Schachtel in den Papierkorb gelegt.')).toBeVisible();
		await expect(link('#4 48 von 50 angebrochen')).toHaveCount(0);
		await button('Rückgängig').click();
		await expect(link('#4 48 von 50 angebrochen')).toBeVisible();
	});
});
