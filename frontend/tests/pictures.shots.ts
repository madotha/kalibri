import { call, expect, initialPassword, test } from './fixtures.ts';
import type { Browser, BrowserContext, Page } from '@playwright/test';
import { base32Decode, codeAt, nowStep } from './otp.ts';

// The screenshots of docs/wiki/images/, run by ./dev pictures only (playwright.pictures.config.ts). The install is a
// new one whose inventory `kalibri admin demo-seed admin` has just filled: everything shown is invented. The event
// is added here, through the API, with invented first names.

/** Made up for the test install, which is removed after it. */
const PASSWORD = 'demo: six magpies polish the spoons';
/** The browser's day: two weeks after the last demo session, so the last 12 months hold all of them. */
const TODAY = '2026-03-21T10:00:00+01:00';
const OUT = '/work/pictures';

interface Named {
	id: string;
	name: string;
}

async function shoot(page: Page, name: string): Promise<void> {
	await page.evaluate(() => document.fonts.ready);
	await page.screenshot({ path: `${OUT}/${name}.png`, animations: 'disabled', caret: 'hide' });
}

/** Scrolls so that the element is at the top of the window. */
async function toTop(page: Page, selector: string): Promise<void> {
	await page
		.locator(selector)
		.first()
		.evaluate((element) => element.scrollIntoView({ block: 'start' }));
}

/** The same sign-in on a computer's window, one pixel per point. */
async function computer(browser: Browser, page: Page): Promise<BrowserContext> {
	return browser.newContext({
		baseURL: test.info().project.use.baseURL,
		locale: 'de-CH',
		timezoneId: 'Europe/Zurich',
		colorScheme: 'light',
		serviceWorkers: 'block',
		reducedMotion: 'reduce',
		viewport: { width: 1200, height: 700 },
		deviceScaleFactor: 1,
		isMobile: false,
		hasTouch: false,
		storageState: await page.context().storageState()
	});
}

test('the pictures of the wiki', async ({ page, browser }) => {
	await page.clock.setFixedTime(new Date(TODAY));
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

	const { items } = await call<{ items: { id: string; model: string }[] }>(
		page,
		'GET',
		'/api/v1/items'
	);
	const itemId = (model: string) => items.find((item) => item.model === model)?.id as string;
	const products = await call<Named[]>(page, 'GET', '/api/v1/ammo/types');
	const ammo = products.find((p) => p.name === 'FMJ 124gr')?.id as string;
	const lists = await call<{ facilities: Named[] }>(page, 'GET', '/api/v1/lists');
	const hall = lists.facilities.find((f) => f.name === 'Halle 25 m')?.id;

	const costLines = [
		{
			section: 'service',
			description: 'Standmiete',
			quantity_milli: 2000,
			unit_price_rappen: 1200,
			split: 'equal'
		},
		{
			section: 'other',
			description: 'Scheiben und Kleber',
			quantity_milli: 1000,
			unit_price_rappen: 900,
			split: 'by_shots'
		}
	];
	const event = await call<{
		id: string;
		version: number;
		participants: { id: string; name: string | null; is_self: boolean }[];
	}>(page, 'POST', '/api/v1/events', {
		name: 'Frühlingsschiessen (Demo)',
		date: '2026-03-14',
		facility_id: hall,
		participants: [{ is_self: true }, { name: 'Alex' }, { name: 'Kim' }],
		cost_lines: costLines
	});
	await call(page, 'POST', '/api/v1/range-sessions', {
		event_id: event.id,
		date: '2026-03-14',
		facility_id: hall,
		lines: event.participants.map((participant, index) => ({
			participant_id: participant.id,
			item_id: itemId('MP9 Sport'),
			ammo_type_id: ammo,
			shots: [30, 40, 20][index]
		}))
	});

	await test.step('the settlement of the event, on the computer', async () => {
		const context = await computer(browser, page);
		const desktop = await context.newPage();
		await desktop.clock.setFixedTime(new Date(TODAY));
		await desktop.goto(`/events/${event.id}`);
		await desktop.getByRole('button', { name: 'Abschliessen', exact: true }).click();
		await desktop.getByRole('alert').getByRole('button', { name: 'Abschliessen' }).click();
		await expect(desktop.getByText('offen: 2 von 2')).toBeVisible();
		await desktop.getByRole('checkbox', { name: 'Alex: bezahlt' }).check();
		await expect(desktop.getByText('offen: 1 von 2')).toBeVisible();
		await toTop(desktop, 'h2:text-is("Abrechnung")');
		await shoot(desktop, 'event');
		await context.close();
	});

	await test.step('the overview', async () => {
		await page.goto('/');
		await expect(page.getByRole('region', { name: 'Werte', exact: true })).toBeVisible();
		await shoot(page, 'overview');
	});

	await test.step('a weapon', async () => {
		await page.goto(`/items/${itemId('MP9 Sport')}`);
		await expect(page.getByRole('heading', { level: 1 })).toContainText('MP9 Sport');
		await expect(page.getByText('Zuletzt benutzt am')).toBeVisible();
		await shoot(page, 'item');
	});

	await test.step('a session being typed', async () => {
		await page.goto('/sessions/new');
		const line = page.getByRole('region', { name: 'Zeile 1' });
		await line.getByRole('combobox', { name: 'Waffe', exact: true }).click();
		await line.getByRole('option', { name: /MP9 Sport/ }).click();
		await line.getByRole('combobox', { name: 'Munition', exact: true }).click();
		await line.getByRole('option', { name: /FMJ 124gr/ }).click();
		await line.getByRole('textbox', { name: 'Schuss', exact: true }).fill('50');
		await expect(line.getByText(/^Aus: #/)).toBeVisible();
		await line.getByRole('textbox', { name: 'Schuss', exact: true }).blur();
		await line.evaluate((element) => element.scrollIntoView({ block: 'start' }));
		await shoot(page, 'session');
	});

	await test.step('the statistics', async () => {
		await page.goto('/statistics');
		await expect(page.getByRole('img', { name: /^Kosten pro Monat/ })).toBeVisible();
		await shoot(page, 'statistics');
	});
});
