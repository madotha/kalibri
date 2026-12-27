// Inside the Playwright container: http://localhost:8080 leads to the app of the test install. The browser must see
// "localhost": a secure context, and the app's PUBLIC_URL. Started by playwright.config.ts (webServer).
import { connect, createServer } from 'node:net';

createServer((browser) => {
	const app = connect(8080, 'app');
	browser.pipe(app);
	app.pipe(browser);
	app.on('error', () => browser.destroy());
	browser.on('error', () => app.destroy());
}).listen(8080, '127.0.0.1');
