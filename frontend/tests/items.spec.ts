import type { Page } from '@playwright/test';
import { call, checkPage, expect, initialPassword, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// Inventar on a phone (M1.6): a knife, a pistol and a borrowed rifle recorded through the form (the pistol with the
// keyboard alone), a serial number revealed and masked again, discreet mode, a disposal and its undo, a draft that
// survives a reload without its serial number, and a version conflict that overwrites nothing. Needs a database that
// was just created; the first run goes through the API (first-run.spec.ts tests it). What the server refuses, and that
// no class A value is in a list or detail answer, is tested there (tests/server/items.rs).

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: four otters guard the weir';
const SERIAL = 'DEMO-P17-0001';

/** Everything the page keeps on the device, as one text. */
const onDevice = (page: Page) =>
	page.evaluate(() =>
		JSON.stringify([{ ...localStorage }, { ...sessionStorage }, document.cookie, location.href])
	);

test('items: record, reveal, discreet mode, dispose, draft, conflict', async ({ page, guard }) => {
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
	/** Opens the form from the list, and waits for it: the list has an "Art" of its own (the filter). */
	const openForm = async () => {
		await page.getByRole('link', { name: 'Neuer Gegenstand' }).click();
		await expect(page.getByRole('heading', { name: 'Neuer Gegenstand' })).toBeVisible();
	};
	const toList = async () => {
		await page.getByRole('link', { name: 'Zurück zum Inventar' }).click();
		await expect(page.getByRole('heading', { name: 'Inventar', exact: true })).toBeVisible();
	};
	/** Picks from a picker, or makes the entry; done when the list has closed (making one waits for the server). */
	const pick = async (label: string, typed: string, choice: string) => {
		await combo(label).fill(typed);
		await option(choice).click();
		await expect(combo(label)).toHaveAttribute('aria-expanded', 'false');
	};

	await test.step('the empty inventory and the empty form', async () => {
		await page.goto('/');
		await page.getByRole('link', { name: 'Inventar' }).click();
		await expect(page.getByText(/^Noch keine Gegenstände/)).toBeVisible();
		await checkPage(page);
		await openForm();
		await expect(combo('Art')).toBeVisible();
		await checkPage(page);
	});

	await test.step('a knife, then "save and next" keeps the Art and the vendor', async () => {
		await pick('Art', 'Mess', 'Messer');
		await pick('Unterklasse (optional)', 'Taschen', 'Taschenmesser');
		await pick('Hersteller (optional)', 'Demo Messerwerk', 'Neu anlegen: «Demo Messerwerk»');
		await field('Modell').fill('Demo Ranger');
		// A knife has no calibre.
		await expect(combo('Kaliber hinzufügen')).toHaveCount(0);
		await pick('Kaufort (optional)', 'Demo Laden', 'Neu anlegen: «Demo Laden»');
		await page.getByRole('textbox', { name: 'Bezahlter Preis (optional)' }).fill('70');
		await checkPage(page);
		await button('Speichern und nächster').click();
		await expect(page.getByText('«Demo Ranger» gespeichert.')).toBeVisible();
		await expect(combo('Art')).toHaveValue('Messer');
		await expect(combo('Kaufort (optional)')).toHaveValue('Demo Laden');
		await expect(field('Modell')).toHaveValue('');
		await button('Kaufort leeren').click();
	});

	await test.step('a pistol with the keyboard alone', async () => {
		await combo('Art').focus();
		await page.keyboard.type('Schuss');
		await page.keyboard.press('Enter');
		await expect(combo('Art')).toHaveValue('Schusswaffe');
		await page.keyboard.press('Tab');
		await expect(combo('Unterklasse (optional)')).toBeFocused();
		await page.keyboard.type('Pistole');
		await page.keyboard.press('Enter');
		await page.keyboard.press('Tab');
		await expect(button('Unterklasse leeren')).toBeFocused();
		await page.keyboard.press('Tab');
		await expect(combo('Hersteller (optional)')).toBeFocused();
		await page.keyboard.type('Demo Arms');
		await expect(option('Neu anlegen: «Demo Arms»')).toBeVisible();
		await page.keyboard.press('Enter');
		// The field shows what is typed while the new entry is made: done when the list has closed.
		await expect(combo('Hersteller (optional)')).toHaveAttribute('aria-expanded', 'false');
		await expect(combo('Hersteller (optional)')).toHaveValue('Demo Arms');
		await page.keyboard.press('Tab');
		await page.keyboard.press('Tab');
		await expect(field('Modell')).toBeFocused();
		await page.keyboard.type('Demo P17');
		await page.keyboard.press('Tab');
		await expect(combo('Kaliber hinzufügen')).toBeFocused();
		// An alias finds its calibre.
		await page.keyboard.type('9mm para');
		await page.keyboard.press('Enter');
		await expect(button('Entfernen: 9mm Luger')).toBeVisible();
		await page.keyboard.press('Tab');
		await expect(field('Seriennummer (optional)')).toBeFocused();
		await page.keyboard.type(SERIAL);
		await checkPage(page);
		// Enter in a field is "Speichern": the item's page follows.
		await page.keyboard.press('Enter');
		await expect(page.getByRole('heading', { name: 'Demo Arms Demo P17' })).toBeVisible();
	});

	await test.step('the serial number: masked, revealed, masked again, never kept', async () => {
		const show = button('Seriennummer anzeigen');
		await expect(show).toBeVisible();
		await expect(page.getByText(SERIAL)).toHaveCount(0);
		await show.click();
		await expect(page.getByText(SERIAL)).toBeVisible();
		await checkPage(page);
		expect(await onDevice(page)).not.toContain(SERIAL);
		await button('Seriennummer verbergen').click();
		await expect(page.getByText(SERIAL)).toHaveCount(0);
		// Leaving the page drops it as well.
		await show.click();
		await expect(page.getByText(SERIAL)).toBeVisible();
		await toList();
		await page.goBack();
		await expect(show).toBeVisible();
		await expect(page.getByText(SERIAL)).toHaveCount(0);
		expect(await onDevice(page)).not.toContain(SERIAL);
	});

	await test.step('too many reveals: a calm message with the wait', async () => {
		guard.allowFailedLoad(/^\/api\/v1\/items\/[^/]+\/sensitive$/);
		await page.route('**/api/v1/items/*/sensitive', (route) =>
			route.fulfill({
				status: 429,
				headers: { 'retry-after': '12', 'content-type': 'application/problem+json' },
				body: JSON.stringify({ status: 429, code: 'too_many_requests' })
			})
		);
		await button('Seriennummer anzeigen').click();
		await expect(
			page.getByText('Bitte in 12 Sekunden noch einmal.', { exact: false })
		).toBeVisible();
		await page.unroute('**/api/v1/items/*/sensitive');
		await button('Seriennummer verbergen').click();
	});

	await test.step('a borrowed rifle, kept apart from every value', async () => {
		await toList();
		await openForm();
		await pick('Art', 'Schuss', 'Schusswaffe');
		await pick('Unterklasse (optional)', 'Gew', 'Gewehr');
		await field('Modell').fill('Demo K31');
		await pick('Kaliber hinzufügen', 'GP11', '7.5x55 Swiss');
		await page.getByRole('radio', { name: 'Leihwaffe' }).check();
		await expect(page.getByRole('heading', { name: 'Leihe' })).toBeVisible();
		await expect(combo('Kaufort (optional)')).toHaveCount(0);
		await field('Verleiher (optional)').fill('Demo Schützenverein');
		await page.getByRole('checkbox', { name: 'Vorgeschichte unbekannt' }).check();
		await checkPage(page);
		await button('Speichern').click();
		await expect(page.getByRole('heading', { name: 'Demo K31' })).toBeVisible();
		await expect(button('Verleiher anzeigen')).toBeVisible();
		await toList();
		const group = (name: string) => page.getByRole('region', { name: new RegExp(`^${name}`) });
		await expect(group('Schusswaffe').getByText('Demo Arms Demo P17')).toBeVisible();
		await expect(group('Messer').getByText('Demo Messerwerk Demo Ranger')).toBeVisible();
		await expect(group('Leihwaffen').getByText('Demo K31')).toBeVisible();
		await expect(page.getByText('Eigene, aktive Gegenstände: 2 ·')).toBeVisible();
		await expect(page.getByText('bezahlt: CHF 70.00')).toBeVisible();
		await expect(page.getByText('Nicht mitgezählt: Leihwaffen 1, Archiv 0')).toBeVisible();
		await checkPage(page);
	});

	await test.step('search, and the serial number found apart', async () => {
		await page.getByRole('searchbox', { name: 'Suchen' }).fill('ranger');
		await expect(page.getByText('Demo Arms Demo P17')).toHaveCount(0);
		await expect(page.getByText('Demo Messerwerk Demo Ranger')).toBeVisible();
		await page.getByRole('searchbox', { name: 'Suchen' }).fill('');
		await page.getByText('Nach Seriennummer suchen').click();
		await field('Vollständige Seriennummer').fill(SERIAL.toLowerCase());
		await button('Suchen').click();
		await expect(page.getByText('Demo Messerwerk Demo Ranger')).toHaveCount(0);
		await expect(page.getByText('Demo Arms Demo P17')).toBeVisible();
		await expect(field('Vollständige Seriennummer')).toHaveValue('');
		expect(await onDevice(page)).not.toContain('P17-0001');
		await button('Alle wieder zeigen').click();
		await expect(page.getByText('Demo Messerwerk Demo Ranger')).toBeVisible();
	});

	await test.step('discreet mode hides values, totals and makers, and stays on', async () => {
		const discreet = button('Diskretmodus');
		await expect(page.getByText('CHF 70.00').first()).toBeVisible();
		await discreet.click();
		await expect(discreet).toHaveAttribute('aria-pressed', 'true');
		await expect(page.getByText('CHF 70.00')).toHaveCount(0);
		await expect(page.getByText('Summen im Diskretmodus verborgen.')).toBeVisible();
		await expect(page.getByText('Demo Arms Demo P17')).toHaveCount(0);
		await expect(page.getByText('Demo P17', { exact: true })).toBeVisible();
		await page.reload();
		await expect(discreet).toHaveAttribute('aria-pressed', 'true');
		await expect(page.getByText('Demo Ranger', { exact: true })).toBeVisible();
		await checkPage(page);
		await page.getByText('Demo Ranger', { exact: true }).click();
		await expect(page.getByRole('heading', { name: 'Demo Ranger' })).toBeVisible();
		await expect(page.getByText('•••', { exact: true })).toBeVisible();
		await expect(page.getByText('CHF 70.00')).toHaveCount(0);
		await discreet.click();
		await expect(page.getByText('CHF 70.00')).toBeVisible();
	});

	await test.step('dispose of the knife, find it in the archive, undo', async () => {
		await button('Veräussern').click();
		await page.getByRole('radio', { name: 'Verkauft' }).check();
		await page.getByRole('textbox', { name: 'Preis (optional)' }).fill('50');
		await field('Käufer (optional)').fill('Demo Käufer');
		await checkPage(page);
		await button('Jetzt veräussern').click();
		await expect(page.getByText(/^Veräussert\./)).toBeVisible();
		await expect(button('Käufer anzeigen')).toBeVisible();
		await expect(page.getByText('Demo Käufer')).toHaveCount(0);
		await checkPage(page);
		await toList();
		await expect(page.getByText('Demo Messerwerk Demo Ranger')).toHaveCount(0);
		await page.getByRole('combobox', { name: 'Zeigen' }).selectOption('all');
		const archive = page.getByRole('region', { name: /^Archiv/ });
		await expect(archive.getByText('Demo Messerwerk Demo Ranger')).toBeVisible();
		await expect(page.getByText('Nicht mitgezählt: Leihwaffen 1, Archiv 1')).toBeVisible();
		await archive.getByText('Demo Messerwerk Demo Ranger').click();
		await button('Veräusserung rückgängig machen').click();
		await expect(page.getByText('Wieder im Inventar.')).toBeVisible();
		await expect(button('Veräussern')).toBeVisible();
	});

	await test.step('a draft survives a reload, the serial number does not', async () => {
		await page.goto('/items/new');
		await pick('Art', 'Mess', 'Messer');
		await field('Modell').fill('Demo Entwurf');
		await field('Seriennummer (optional)').fill('DEMO-DRAFT-1');
		await expect.poll(() => onDevice(page)).toContain('Demo Entwurf');
		expect(await onDevice(page)).not.toContain('DEMO-DRAFT-1');
		await page.reload();
		await expect(field('Modell')).toHaveValue('Demo Entwurf');
		await expect(combo('Art')).toHaveValue('Messer');
		await expect(field('Seriennummer (optional)')).toHaveValue('');
		await checkPage(page);
		await button('Abbrechen').click();
		await expect(page.getByRole('heading', { name: 'Inventar' })).toBeVisible();
		expect(await onDevice(page)).not.toContain('Demo Entwurf');
	});

	await test.step('a change made elsewhere is never overwritten silently', async () => {
		await page.getByText('Demo Arms Demo P17').click();
		await page.getByRole('link', { name: 'Bearbeiten' }).click();
		await expect(page.getByRole('heading', { name: 'Gegenstand bearbeiten' })).toBeVisible();
		await expect(field('Modell')).toHaveValue('Demo P17');
		const id = new URL(page.url()).pathname.split('/')[2];
		// Another device saves first.
		const stored = await call<{ category_id: string; version: number }>(
			page,
			'GET',
			`/api/v1/items/${id}`
		);
		await call(page, 'PUT', `/api/v1/items/${id}`, {
			category_id: stored.category_id,
			model: 'Demo P17 elsewhere',
			version: stored.version
		});
		guard.allowFailedLoad(new RegExp(`^/api/v1/items/${id}$`));
		await field('Modell').fill('Demo P17 here');
		await button('Speichern').click();
		await expect(page.getByText(/inzwischen anderswo geändert/)).toBeVisible();
		await expect(field('Modell')).toHaveValue('Demo P17 here');
		await checkPage(page);
		await button('Gespeicherte Fassung laden').click();
		await expect(field('Modell')).toHaveValue('Demo P17 elsewhere');
	});
});
