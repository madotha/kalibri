/**
 * What the service worker (src/service-worker.ts) may keep and answer, as pure functions, so the rules are tested
 * without a browser. Only the app shell is ever cached: `index.html` and the files of the build. Never anything under
 * `/api` (concept/security-and-privacy.md 6).
 */

/** Every cache of this app starts with this prefix; old versions are removed on activation. */
export const PREFIX = 'kalibri-shell-';
/** The one page of the app: every route is answered by it, as on the server. */
export const SHELL = '/index.html';
/** The worker's own file: the browser looks after it, and a cached one would keep an update away. */
const WORKER = '/service-worker.js';

export function isApi(path: string): boolean {
	return path === '/api' || path.startsWith('/api/');
}

/** Like the server: paths with a file extension and `/_app/` are files, not app routes. */
function isFile(path: string): boolean {
	return path.startsWith('/_app/') || (path.split('/').pop() ?? '').includes('.');
}

/** What is fetched when the worker is installed: the shell and the build's and static files, nothing else. */
export function precacheList(files: readonly string[]): string[] {
	const absolute = files.map((path) => `/${path.replace(/^\//, '')}`);
	return [...new Set([SHELL, ...absolute])].filter((path) => !isApi(path) && path !== WORKER);
}

/** The parts of a `Response` the rule reads; tests pass their own. */
export interface Answer {
	ok: boolean;
	redirected: boolean;
	headers: Pick<Headers, 'get' | 'has'>;
}

/**
 * Whether an answer may be put into a cache: a plain success that the server does not mark `no-store` or `private` and
 * that sets no cookie. (A browser hides `Set-Cookie` from scripts, so there the last rule cannot bite; the server sets
 * no cookie on a file, which its own tests pin, and nothing but the files of the list is ever fetched for the cache.)
 */
export function cacheable(response: Answer): boolean {
	const control = response.headers.get('cache-control') ?? '';
	return (
		response.ok &&
		!response.redirected &&
		!/\b(no-store|private)\b/i.test(control) &&
		!response.headers.has('set-cookie')
	);
}

/**
 * How the worker answers a request: with the shell (a page of the app), with its copy of a file of the list, or not at
 * all (`null`: the browser does what it does without a worker). `/api`, other origins and anything but GET are never
 * the worker's.
 */
export function answerFor(
	request: { method: string; url: string; mode: string },
	origin: string,
	precache: readonly string[]
): { shell: true } | { file: string } | null {
	if (request.method !== 'GET') return null;
	const url = new URL(request.url);
	if (url.origin !== origin || isApi(url.pathname)) return null;
	if (request.mode === 'navigate' && !isFile(url.pathname)) return { shell: true };
	return precache.includes(url.pathname) ? { file: url.pathname } : null;
}
