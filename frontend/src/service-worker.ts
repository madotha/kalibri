// The service worker: keeps the app shell (index.html and the build's files) in a cache, so the app opens without a
// network. Nothing else is cached; there is no offline copy of any data. Ported from Gefuel, without its push messages.
// Rules, in this order of importance (src/lib/pwa/cache-rules.ts, tested there):
//   1. `/api` is never cached and never answered by the worker, not even a failed request.
//   2. A response with `Cache-Control: no-store` (or a cookie) is never put into a cache.
//   3. A new version waits until the app asks for it (message SKIP_WAITING): it never takes over in the middle of a form.
// Registered only where the browser allows it (src/lib/pwa/update.svelte.ts): not over plain http:// at a private address.
import { version } from '$app/env';
import { assets, immutable } from '$app/manifest';
import { self as worker } from '$app/service-worker';
import { answerFor, cacheable, precacheList, PREFIX, SHELL } from './lib/pwa/cache-rules.ts';

const CACHE = `${PREFIX}${version}`;
/** The SvelteKit manifest lists paths relative to the root; the app lives at the root of its origin. */
const PRECACHE = precacheList([...immutable, ...assets].map(({ path }) => path));

worker.addEventListener('install', (event) => {
	event.waitUntil(
		(async () => {
			const cache = await caches.open(CACHE);
			await Promise.all(
				PRECACHE.map(async (path) => {
					// `reload`: the shell and the files of this very version, not an older copy from the browser's HTTP cache.
					const response = await fetch(new Request(path, { cache: 'reload' }));
					if (!cacheable(response)) throw new Error(`not cacheable: ${path} (${response.status})`);
					await cache.put(path, response);
				})
			);
		})()
	);
});

worker.addEventListener('activate', (event) => {
	event.waitUntil(
		(async () => {
			for (const key of await caches.keys()) {
				if (key.startsWith(PREFIX) && key !== CACHE) await caches.delete(key);
			}
			await worker.clients.claim();
		})()
	);
});

/**
 * The shell is kept with its headers, and a new server may send stricter ones with the same page. So it is fetched again
 * with every page load, and replaces the copy only when it is the same page: that of a new version belongs to a new
 * worker.
 */
async function renewShell(): Promise<void> {
	try {
		const cache = await caches.open(CACHE);
		const [kept, fresh] = await Promise.all([
			cache.match(SHELL),
			fetch(new Request(SHELL, { cache: 'reload' }))
		]);
		if (!kept || !cacheable(fresh)) return;
		const [before, now] = await Promise.all([kept.text(), fresh.clone().text()]);
		if (before === now) await cache.put(SHELL, fresh);
	} catch {
		// No connection: the copy stays.
	}
}

worker.addEventListener('message', (event) => {
	if (event.data?.type === 'SKIP_WAITING') void worker.skipWaiting();
});

worker.addEventListener('fetch', (event) => {
	const { request } = event;
	const answer = answerFor(request, worker.location.origin, PRECACHE);
	if (answer === null) return;
	const path = 'file' in answer ? answer.file : SHELL;
	if ('shell' in answer) event.waitUntil(renewShell());
	event.respondWith(
		caches.open(CACHE).then(async (cache) => (await cache.match(path)) ?? fetch(request))
	);
});
