/**
 * Client for the Kalibri API, cut down from Gefuel's. The types are written by hand until M0.9 generates them
 * from the OpenAPI document.
 *
 * Same origin only (relative /api/v1 paths), JSON only, cookies sent by the browser. Errors arrive as
 * application/problem+json with a stable `code`; they are turned into a `Failure` the pages act on: 401 means
 * "sign in", 429 and 503 carry the seconds from Retry-After.
 */

/** The signed-in user's account (`GET /api/v1/me`, and the answer to a sign-in). */
export interface Me {
	id: string;
	username: string;
	display_name: string;
	is_admin: boolean;
	must_change_password: boolean;
	language: string | null;
	color_mode: 'system' | 'light' | 'dark';
}

export interface LoginRequest {
	username: string;
	password: string;
}

/** One of the user's sessions. */
export interface SessionInfo {
	id: string;
	current: boolean;
	auth_method: string;
	signed_in_at: string;
	last_seen_at: string;
	user_agent: string | null;
}

export interface FieldError {
	field: string;
	code: string;
}

export type Failure =
	/** No (valid) session: go to the sign-in page. */
	| { kind: 'unauthorized'; code: string }
	/** 429 (rate limit, sign-in pause) or 503 (busy, unavailable); retry after `seconds` if known. */
	| { kind: 'retry'; status: number; code: string; seconds: number | null }
	/** 422 with the rejected fields. */
	| { kind: 'validation'; errors: FieldError[] }
	/** Any other answer, e.g. invalid_credentials, cross_site, not_found, internal. */
	| { kind: 'problem'; status: number; code: string; requestId: string | null }
	/** No answer at all (offline, server down, blocked). */
	| { kind: 'network' };

export class ApiError extends Error {
	constructor(readonly failure: Failure) {
		super(`API request failed: ${failure.kind}`);
		this.name = 'ApiError';
	}
}

/** The failure behind an error thrown by `request`; anything else counts as a network failure. */
export function failureOf(error: unknown): Failure {
	return error instanceof ApiError ? error.failure : { kind: 'network' };
}

/** Seconds from a Retry-After header: delta-seconds or an HTTP date; null if missing or invalid. */
export function parseRetryAfter(value: string | null, now: number = Date.now()): number | null {
	if (value === null) return null;
	const text = value.trim();
	if (/^\d+$/.test(text)) return Number(text);
	// An HTTP date ("Sun, 20 Dec 2026 12:00:30 GMT"), not some other number.
	if (!/^[A-Za-z]{3}, /.test(text)) return null;
	const at = Date.parse(text);
	if (Number.isNaN(at)) return null;
	return Math.max(0, Math.ceil((at - now) / 1000));
}

const isObject = (value: unknown): value is Record<string, unknown> =>
	typeof value === 'object' && value !== null && !Array.isArray(value);

function fieldErrorsOf(value: unknown): FieldError[] {
	if (!Array.isArray(value)) return [];
	return value
		.filter(isObject)
		.filter((e) => typeof e.field === 'string' && typeof e.code === 'string')
		.map((e) => ({ field: e.field as string, code: e.code as string }));
}

/** Maps an error answer (status, headers, parsed body or null) to a Failure. */
export function toFailure(status: number, headers: Headers, body: unknown): Failure {
	const problem = isObject(body) ? body : {};
	const code = typeof problem.code === 'string' ? problem.code : '';
	// invalid_credentials is a failed sign-in, not a missing session.
	if (status === 401 && code !== 'invalid_credentials') {
		return { kind: 'unauthorized', code: code || 'unauthorized' };
	}
	if (status === 429 || status === 503) {
		return { kind: 'retry', status, code, seconds: parseRetryAfter(headers.get('retry-after')) };
	}
	if (status === 422 && code === 'validation') {
		return { kind: 'validation', errors: fieldErrorsOf(problem.errors) };
	}
	return {
		kind: 'problem',
		status,
		code,
		requestId: typeof problem.request_id === 'string' ? problem.request_id : null
	};
}

export type Fetch = typeof fetch;
type Method = 'GET' | 'POST' | 'DELETE';

/** One API call. Throws ApiError for anything but a 2xx answer. */
export async function request<T>(
	method: Method,
	path: `/api/v1/${string}`,
	body?: unknown,
	fetchFn: Fetch = fetch
): Promise<T> {
	// Relative paths only: the app never talks to another origin.
	if (!path.startsWith('/api/v1/') || path.includes('//')) {
		throw new Error(`not an API path: ${path}`);
	}
	const headers: Record<string, string> = { accept: 'application/json' };
	if (body !== undefined) headers['content-type'] = 'application/json';
	let response: Response;
	try {
		response = await fetchFn(path, {
			method,
			headers,
			body: body === undefined ? undefined : JSON.stringify(body),
			credentials: 'same-origin',
			cache: 'no-store',
			redirect: 'error'
		});
	} catch {
		throw new ApiError({ kind: 'network' });
	}
	if (response.ok) {
		if (response.status === 204) return undefined as T;
		return (await response.json()) as T;
	}
	let parsed: unknown = null;
	try {
		parsed = await response.json();
	} catch {
		// Not JSON (e.g. a proxy's error page): the status alone decides.
	}
	throw new ApiError(toFailure(response.status, response.headers, parsed));
}

const sessionPath = (id: string) => `/api/v1/me/sessions/${encodeURIComponent(id)}` as const;

/** The endpoints the app uses. */
export const api = {
	me: (fetchFn?: Fetch) => request<Me>('GET', '/api/v1/me', undefined, fetchFn),
	login: (body: LoginRequest) => request<Me>('POST', '/api/v1/auth/login', body),
	logout: () => request<void>('POST', '/api/v1/auth/logout'),
	sessions: () => request<SessionInfo[]>('GET', '/api/v1/me/sessions'),
	endSession: (id: string) => request<void>('DELETE', sessionPath(id)),
	endOtherSessions: () => request<{ ended: number }>('POST', '/api/v1/me/sessions/end-others')
};
