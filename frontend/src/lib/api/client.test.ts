import { describe, expect, it, vi } from 'vitest';
import {
	ApiError,
	api,
	failureOf,
	fieldErrors,
	parseRetryAfter,
	redirectFor,
	request,
	toFailure
} from './client.ts';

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

	it('403 password_change_required sends to the password page, other 403s do not', () => {
		const required = toFailure(403, headers(), { code: 'password_change_required' });
		expect(required).toEqual({ kind: 'password_change_required' });
		expect(redirectFor(required)).toBe('/password');
		const forbidden = toFailure(403, headers(), { code: 'forbidden' });
		expect(forbidden.kind).toBe('problem');
		expect(redirectFor(forbidden)).toBeNull();
		expect(redirectFor(toFailure(401, headers(), null))).toBe('/login');
		expect(redirectFor({ kind: 'network' })).toBeNull();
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
		const failure = toFailure(422, headers(), {
			code: 'validation',
			errors: [{ field: 'new_password', code: 'too_short' }]
		});
		expect(fieldErrors(failure)).toEqual({ new_password: 'too_short' });
		expect(fieldErrors({ kind: 'network' })).toEqual({});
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
