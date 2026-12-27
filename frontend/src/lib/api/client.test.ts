import { describe, expect, it, vi } from 'vitest';
import { ApiError, api, failureOf, parseRetryAfter, request, toFailure } from './client.ts';

const headers = (entries: Record<string, string> = {}) => new Headers(entries);

describe('toFailure', () => {
	it('a failed sign-in is no missing session', () => {
		expect(toFailure(401, headers(), { code: 'invalid_credentials' })).toEqual({
			kind: 'problem',
			status: 401,
			code: 'invalid_credentials',
			requestId: null
		});
		expect(toFailure(401, headers(), { code: 'unauthorized' })).toEqual({
			kind: 'unauthorized',
			code: 'unauthorized'
		});
		expect(toFailure(401, headers(), null)).toEqual({ kind: 'unauthorized', code: 'unauthorized' });
	});

	it('rate limits and pauses carry Retry-After', () => {
		expect(toFailure(429, headers({ 'retry-after': '60' }), { code: 'too_many_requests' })).toEqual(
			{ kind: 'retry', status: 429, code: 'too_many_requests', seconds: 60 }
		);
		expect(toFailure(503, headers(), { code: 'busy' })).toEqual({
			kind: 'retry',
			status: 503,
			code: 'busy',
			seconds: null
		});
	});

	it('validation errors keep only well-formed fields', () => {
		expect(
			toFailure(422, headers(), {
				code: 'validation',
				errors: [{ field: 'body', code: 'invalid' }, { field: 1 }, 'x']
			})
		).toEqual({ kind: 'validation', errors: [{ field: 'body', code: 'invalid' }] });
	});
});

describe('parseRetryAfter', () => {
	it('reads seconds and HTTP dates', () => {
		expect(parseRetryAfter(null)).toBeNull();
		expect(parseRetryAfter(' 6 ')).toBe(6);
		expect(parseRetryAfter('-1')).toBeNull();
		const now = Date.parse('Sun, 20 Dec 2026 12:00:00 GMT');
		expect(parseRetryAfter('Sun, 20 Dec 2026 12:00:30 GMT', now)).toBe(30);
		expect(parseRetryAfter('Sun, 20 Dec 2026 11:00:00 GMT', now)).toBe(0);
		expect(parseRetryAfter('soon')).toBeNull();
	});
});

describe('request', () => {
	it('sends JSON to the own origin with the cookie and no cache', async () => {
		const fetchFn = vi.fn(async () => new Response('{"id":"1"}', { status: 200 }));
		await request('POST', '/api/v1/auth/login', { username: 'a', password: 'b' }, fetchFn);
		expect(fetchFn).toHaveBeenCalledWith('/api/v1/auth/login', {
			method: 'POST',
			headers: { accept: 'application/json', 'content-type': 'application/json' },
			body: '{"username":"a","password":"b"}',
			credentials: 'same-origin',
			cache: 'no-store',
			redirect: 'error'
		});
	});

	it('refuses paths outside the API', async () => {
		await expect(request('GET', '/api/v1//evil.example' as '/api/v1/x')).rejects.toThrow(
			'not an API path'
		);
	});

	it('turns answers and missing answers into failures', async () => {
		const problem = new Response('{"code":"invalid_credentials"}', { status: 401 });
		const error = await request('GET', '/api/v1/me', undefined, async () => problem).catch(
			(e: unknown) => e
		);
		expect(error).toBeInstanceOf(ApiError);
		expect(failureOf(error)).toMatchObject({ kind: 'problem', code: 'invalid_credentials' });
		const offline = await request('GET', '/api/v1/me', undefined, async () => {
			throw new TypeError('offline');
		}).catch((e: unknown) => e);
		expect(failureOf(offline)).toEqual({ kind: 'network' });
		expect(failureOf(new Error('other'))).toEqual({ kind: 'network' });
	});

	it('a 204 has no body', async () => {
		const fetchFn = vi.fn(async () => new Response(null, { status: 204 }));
		vi.stubGlobal('fetch', fetchFn);
		await expect(api.logout()).resolves.toBeUndefined();
		vi.unstubAllGlobals();
	});
});
