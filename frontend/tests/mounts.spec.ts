import { call, checkPage, expect, initialPassword, test } from './fixtures.ts';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// Accessories on weapons on a phone (M1.7): the open task "Zubehör zuordnen", assigning from the accessory's page (with
// the keyboard alone) and from the weapon's page, a new accessory from the weapon, moving to another weapon, removing,
// a change made elsewhere meanwhile, the value as configured, and the disposal question. Needs a database that was just
// created; the first run goes through the API. Kinds, dates, the value rules, the trash and undo are tested in the API
// (tests/server/mounts.rs).

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: four otters guard the weir';

test('accessories: assign, move, remove, dispose', async ({ page, guard }) => {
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

	const lists = await call<{ categories: { id: string; name: string }[] }>(
		page,
		'GET',
		'/api/v1/lists'
	);
	const category = (name: string) => lists.categories.find((c) => c.name === name)?.id;
	const made = (name: string, model: string, price: number) =>
		call<{ id: string }>(page, 'POST', '/api/v1/items', {
			category_id: category(name),
			model,
			paid_price_rappen: price
		});
	await made('Schusswaffe', 'Demo P17', 60_000);
	const rifle = await made('Schusswaffe', 'Demo K31', 80_000);
	const scope = await made('Zubehör', 'Demo Zielfernrohr', 25_000);

	const combo = (name: string) => page.getByRole('combobox', { name, exact: true });
	const button = (name: string) => page.getByRole('button', { name, exact: true });
	const heading = (name: string) => page.getByRole('heading', { name, exact: true });
	const section = (name: string) => page.getByRole('region', { name, exact: true });
	const toList = async () => {
		await page.getByRole('link', { name: 'Zurück zum Inventar' }).click();
		await expect(heading('Inventar')).toBeVisible();
	};
	const open = async (model: string) => {
		await page.getByRole('link', { name: new RegExp(`^${model}`) }).click();
		await expect(heading(model)).toBeVisible();
	};
	const pick = async (label: string, typed: string, choice: string) => {
		await combo(label).fill(typed);
		await page.getByRole('option', { name: choice, exact: true }).click();
		await expect(combo(label)).toHaveAttribute('aria-expanded', 'false');
	};
	const worn = section('Zubehör');
	const on = section('Zugeordnet zu');

	await test.step('the open task leads to the accessory, assigned with the keyboard', async () => {
		await page.goto('/items');
		await button('Zubehör zuordnen (1)').click();
		await expect(page.getByRole('link', { name: /^Demo P17/ })).toHaveCount(0);
		await checkPage(page);
		await open('Demo Zielfernrohr');
		await expect(on.getByText('Keiner Waffe zugeordnet.')).toBeVisible();
		await button('Waffe zuordnen').focus();
		await page.keyboard.press('Enter');
		await combo('Waffe').focus();
		await page.keyboard.type('P17');
		await page.keyboard.press('Enter');
		await expect(combo('Waffe')).toHaveValue('Demo P17');
		await checkPage(page);
		await button('Speichern').focus();
		await page.keyboard.press('Enter');
		await expect(on.getByText('Zugeordnet.')).toBeVisible();
		await expect(on.getByRole('link', { name: 'Demo P17' })).toBeVisible();
		await checkPage(page);
		await toList();
		await expect(button('Zubehör zuordnen (1)')).toHaveCount(0);
		await expect(page.getByText('Zubehör: 1')).toBeVisible();
	});

	await test.step('the weapon shows it, its value as configured, and takes a new one', async () => {
		await open('Demo P17');
		await expect(worn.getByRole('link', { name: /Demo Zielfernrohr/ })).toBeVisible();
		await expect(worn.getByText('CHF 850.00')).toBeVisible();
		await checkPage(page);
		await worn.getByRole('link', { name: 'Neues Zubehör' }).click();
		await expect(heading('Neuer Gegenstand')).toBeVisible();
		await expect(combo('Art')).toHaveValue('Zubehör');
		await expect(combo('Zugeordnet zu (optional)')).toHaveValue('Demo P17');
		await page.getByRole('textbox', { name: 'Modell', exact: true }).fill('Demo Magazin');
		await checkPage(page);
		await button('Speichern').click();
		await expect(heading('Demo P17')).toBeVisible();
		await expect(worn.getByRole('link', { name: /Demo Magazin/ })).toBeVisible();
		await expect(worn.getByText('Ohne bezahlten Preis: 1')).toBeVisible();
	});

	await test.step('move to the other weapon', async () => {
		await worn.getByRole('link', { name: /Demo Zielfernrohr/ }).click();
		await expect(heading('Demo Zielfernrohr')).toBeVisible();
		await button('Ändern').click();
		await pick('Waffe', 'K31', 'Demo K31');
		await button('Speichern').click();
		await expect(on.getByRole('link', { name: 'Demo K31' })).toBeVisible();
		await on.getByRole('link', { name: 'Demo K31' }).click();
		await expect(heading('Demo K31')).toBeVisible();
		await expect(worn.getByRole('link', { name: /Demo Zielfernrohr/ })).toBeVisible();
		await expect(worn.getByText("CHF 1'050.00")).toBeVisible();
		// The history keeps both weapons (the counting is tested in the API).
		await worn.getByRole('link', { name: /Demo Zielfernrohr/ }).click();
		await expect(heading('Demo Zielfernrohr')).toBeVisible();
		const history = section('Verlauf der Zuordnungen');
		await expect(history.getByRole('link')).toHaveText(['Demo K31', 'Demo P17']);
		await checkPage(page);
		await history.getByRole('link', { name: 'Demo K31' }).click();
		await expect(heading('Demo K31')).toBeVisible();
	});

	await test.step('remove it on the weapon, and assign it there again', async () => {
		await button('Entfernen: Demo Zielfernrohr').click();
		await expect(page.getByText('Zuordnung von «Demo Zielfernrohr» beenden?')).toBeVisible();
		await checkPage(page);
		await button('Zuordnung beenden').click();
		await expect(worn.getByText('Zuordnung beendet.')).toBeVisible();
		await expect(worn.getByText('Kein Zubehör zugeordnet.')).toBeVisible();
		await button('Zubehör zuordnen').click();
		await pick('Zubehör', 'Zielf', 'Demo Zielfernrohr');
		await checkPage(page);
		await button('Speichern').click();
		await expect(worn.getByRole('link', { name: /Demo Zielfernrohr/ })).toBeVisible();
	});

	await test.step('a move made elsewhere is not overwritten', async () => {
		await worn.getByRole('link', { name: /Demo Zielfernrohr/ }).click();
		await expect(heading('Demo Zielfernrohr')).toBeVisible();
		await button('Entfernen').click();
		// Another device moves it first.
		const items = await call<{ items: { id: string; model: string }[] }>(
			page,
			'GET',
			'/api/v1/items?kind=shooting'
		);
		const pistol = items.items.find((i) => i.model === 'Demo P17')?.id;
		await call(page, 'PUT', `/api/v1/items/${scope.id}/mount`, {
			host_id: pistol,
			from_host_id: rifle.id
		});
		guard.allowFailedLoad(new RegExp(`^/api/v1/items/${scope.id}/mount$`));
		await button('Zuordnung beenden').click();
		await expect(on.getByText(/inzwischen geändert/)).toBeVisible();
		await expect(on.getByRole('link', { name: 'Demo P17' })).toBeVisible();
		await button('Abbrechen').click();
	});

	await test.step('disposing of the weapon asks about its accessories', async () => {
		await on.getByRole('link', { name: 'Demo P17' }).click();
		await expect(heading('Demo P17')).toBeVisible();
		await button('Veräussern').click();
		await page.getByRole('radio', { name: 'Verkauft' }).check();
		await page.getByRole('checkbox', { name: 'Geht mit: Demo Magazin' }).check();
		await expect(
			page.getByRole('checkbox', { name: 'Geht mit: Demo Zielfernrohr' })
		).not.toBeChecked();
		await checkPage(page);
		await button('Jetzt veräussern').click();
		await expect(page.getByText(/^Veräussert\./)).toBeVisible();
		await expect(worn).toHaveCount(0);
		await toList();
		// The one that stayed is free again; the other went along.
		await button('Zubehör zuordnen (1)').click();
		await expect(page.getByRole('link', { name: /^Demo Zielfernrohr/ })).toBeVisible();
		await expect(page.getByRole('link', { name: /^Demo Magazin/ })).toHaveCount(0);
	});
});
