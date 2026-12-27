import { defineConfig, devices } from '@playwright/test';

// Browser tests against the production image, run by ./dev e2e (never on the host). The address is the app's default
// PUBLIC_URL, so cookies, CSRF checks and the secure-context features of the browser behave as for a real install;
// tests/forwarder.ts leads it to the app's container. Ported from Gefuel.
export default defineConfig({
	testDir: './tests',
	testMatch: '*.spec.ts',
	outputDir: './test-results',
	// One test at a time, no retries: a test that fails only sometimes is a bug.
	workers: 1,
	fullyParallel: false,
	retries: 0,
	// A whole flow with axe on every page, in an emulated phone browser.
	timeout: 90_000,
	expect: { timeout: 10_000 },
	forbidOnly: true,
	reporter: [['list']],
	webServer: { command: 'node tests/forwarder.ts', port: 8080, reuseExistingServer: false },
	use: {
		baseURL: 'http://localhost:8080',
		// German is the default language; the browser asks for it.
		locale: 'de-CH',
		// A service worker hides requests from the guards.
		serviceWorkers: 'block',
		// Nothing moves: axe never measures in the middle of a fade.
		contextOptions: { reducedMotion: 'reduce' },
		trace: 'retain-on-failure',
		screenshot: 'only-on-failure'
	},
	projects: [
		// The narrowest phone the app is made for, in Safari's engine: the short check runs only this one. One pixel per
		// point: without a graphics chip, more takes longer and shows the same layout.
		{
			name: 'phone',
			use: {
				...devices['iPhone SE'],
				viewport: { width: 360, height: 640 },
				deviceScaleFactor: 1
			}
		},
		// The full check also: the wide layout, in Chromium (Android phones and most computers).
		{ name: 'desktop', use: { ...devices['Desktop Chrome'] } }
	]
});
