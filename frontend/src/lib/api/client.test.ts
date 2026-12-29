import { describe, expect, it, vi } from 'vitest';
import {
	ApiError,
	api,
	attachmentName,
	download,
	failureOf,
	fieldErrors,
	goToProvider,
	needsSecondFactor,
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

	it('403 second_factor_required sends to the set-up; step_up_required stays for the dialog', () => {
		const setUp = toFailure(403, headers(), { code: 'second_factor_required' });
		expect(setUp).toEqual({ kind: 'second_factor_required' });
		expect(redirectFor(setUp)).toBe('/second-factor');
		const stepUp = toFailure(403, headers(), { code: 'step_up_required' });
		expect(stepUp).toEqual({ kind: 'step_up_required' });
		expect(redirectFor(stepUp)).toBeNull();
	});

	it('a used-up code step is a missing session with its reason', () => {
		expect(toFailure(401, headers(), { code: 'totp_attempts_used_up' })).toEqual({
			kind: 'unauthorized',
			code: 'totp_attempts_used_up'
		});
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

describe('break-glass', () => {
	it('carries how many accounts break-glass would lock out', () => {
		const body = { code: 'users_without_single_sign_on', affected_users: 3 };
		expect(toFailure(409, headers(), body)).toEqual({
			kind: 'problem',
			status: 409,
			code: 'users_without_single_sign_on',
			requestId: null,
			affectedUsers: 3
		});
	});
});

describe('needsSecondFactor', () => {
	it('tells the code step from a finished sign-in', () => {
		expect(needsSecondFactor({ second_factor: 'totp' })).toBe(true);
		expect(
			needsSecondFactor({
				id: '1',
				username: 'alice',
				display_name: 'Alice',
				is_admin: false,
				must_change_password: false,
				setup_pending: false,
				second_factor_enabled: true,
				second_factor_setup_required: false,
				language: null,
				color_mode: 'system'
			})
		).toBe(false);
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

describe('download', () => {
	it('posts the choice and answers the file with its name', async () => {
		const fetchFn = vi.fn(
			async () =>
				new Response('a;b\r\n', {
					status: 200,
					headers: {
						'content-type': 'text/csv; charset=utf-8',
						'content-disposition': 'attachment; filename="kalibri-inventar-2026-12-29.csv"'
					}
				})
		);
		const file = await download(
			'/api/v1/export/items',
			{ format: 'csv', sensitive: false },
			'fallback.csv',
			fetchFn
		);
		expect(fetchFn).toHaveBeenCalledWith('/api/v1/export/items', {
			method: 'POST',
			headers: { accept: '*/*', 'content-type': 'application/json' },
			body: '{"format":"csv","sensitive":false}',
			credentials: 'same-origin',
			cache: 'no-store',
			redirect: 'error'
		});
		expect(file.fileName).toBe('kalibri-inventar-2026-12-29.csv');
		expect(await file.blob.text()).toBe('a;b\r\n');
	});

	it('maps a refusal like any request, so the step-up dialog can ask', async () => {
		const refused = new Response('{"code":"step_up_required"}', { status: 403 });
		const error = await download('/api/v1/export/all', {}, 'x.json', async () => refused).catch(
			(e: unknown) => e
		);
		expect(failureOf(error)).toEqual({ kind: 'step_up_required' });
	});

	it('takes only a plain file name from the header', () => {
		expect(attachmentName('attachment; filename="kalibri-all-2026-12-29.json"', 'x')).toBe(
			'kalibri-all-2026-12-29.json'
		);
		expect(attachmentName('attachment; filename="../evil.sh"', 'x')).toBe('x');
		expect(attachmentName(null, 'x')).toBe('x');
	});
});

describe('goToProvider', () => {
	it('goes to https providers and to http only on a loopback address', () => {
		const went: string[] = [];
		const go = (url: string) => goToProvider({ authorization_url: url }, (to) => went.push(to));
		go('https://id.example.org/authorize?state=x');
		go('http://127.0.0.1:9000/authorize');
		go('http://localhost:9000/authorize');
		expect(went).toEqual([
			'https://id.example.org/authorize?state=x',
			'http://127.0.0.1:9000/authorize',
			'http://localhost:9000/authorize'
		]);
		for (const url of [
			'http://id.example.org/authorize',
			'javascript:alert(1)',
			'data:text/html,x'
		]) {
			expect(() => go(url), url).toThrow(ApiError);
		}
		expect(went).toHaveLength(3);
	});
});
