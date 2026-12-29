import { describe, expect, it } from 'vitest';
import { answerFor, cacheable, precacheList, SHELL } from './cache-rules.ts';

const ORIGIN = 'https://kalibri.example.org';
const list = precacheList([
	'_app/immutable/entry/start.js',
	'/manifest.webmanifest',
	'service-worker.js',
	'api/v1/me'
]);

describe('precacheList', () => {
	it('holds the shell and the files, never /api or the worker itself', () => {
		expect(list).toEqual([SHELL, '/_app/immutable/entry/start.js', '/manifest.webmanifest']);
	});
});

describe('cacheable', () => {
	const answer = (headers: Record<string, string> = {}, more = {}) => ({
		ok: true,
		redirected: false,
		headers: new Map(Object.entries(headers)) as unknown as Headers,
		...more
	});

	it('takes what the server sends for files', () => {
		expect(cacheable(answer({ 'cache-control': 'no-cache' }))).toBe(true);
		expect(cacheable(answer({ 'cache-control': 'public, max-age=31536000, immutable' }))).toBe(
			true
		);
	});

	it.each<[string, ReturnType<typeof answer>]>([
		['no-store', answer({ 'cache-control': 'no-store' })],
		['no-store among others', answer({ 'cache-control': 'max-age=0, NO-STORE' })],
		['private', answer({ 'cache-control': 'private' })],
		['a cookie', answer({ 'set-cookie': 'a=b' })],
		['an error', answer({}, { ok: false })],
		['a redirect', answer({}, { redirected: true })]
	])('refuses %s', (_, response) => {
		expect(cacheable(response)).toBe(false);
	});
});

describe('answerFor', () => {
	const get = (path: string, mode = 'cors', method = 'GET') =>
		answerFor({ method, mode, url: new URL(path, ORIGIN).href }, ORIGIN, list);

	it('answers pages of the app with the shell and listed files with their copy', () => {
		expect(get('/', 'navigate')).toEqual({ shell: true });
		expect(get('/security?oidc=linked', 'navigate')).toEqual({ shell: true });
		expect(get('/_app/immutable/entry/start.js')).toEqual({
			file: '/_app/immutable/entry/start.js'
		});
	});

	it.each<[string, string, string?, string?]>([
		['an API request', '/api/v1/me'],
		[
			'the revealed values of an item',
			'/api/v1/items/0190a2b4-0000-7000-8000-000000000001/sensitive'
		],
		['an API address typed into the bar', '/api/v1/auth/oidc/callback?code=x', 'navigate'],
		['/api itself', '/api', 'navigate'],
		['a POST', '/', 'navigate', 'POST'],
		['another origin', 'https://elsewhere.example/', 'navigate'],
		['a file that is not of the list', '/robots.txt'],
		['a missing file opened as a page', '/missing.png', 'navigate']
	])('leaves %s to the browser', (_, path, mode, method) => {
		expect(get(path, mode, method)).toBeNull();
	});
});
