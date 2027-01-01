import { defineConfig, devices } from '@playwright/test';
import base from './playwright.config.ts';

// The screenshots of the wiki and the README, taken by ./dev pictures from a test install with the demo data
// (tests/pictures.shots.ts). Not a test run: ./dev e2e and CI use playwright.config.ts, which does not see it.
export default defineConfig({
	...base,
	testMatch: 'pictures.shots.ts',
	projects: [
		{
			name: 'pictures',
			use: {
				...devices['Pixel 7'],
				viewport: { width: 390, height: 844 },
				deviceScaleFactor: 2,
				colorScheme: 'light',
				timezoneId: 'Europe/Zurich',
				// The browser's own date fields follow its language, not the page's locale.
				launchOptions: { args: ['--lang=de-CH'], env: { LANGUAGE: 'de_CH' } }
			}
		}
	]
});
