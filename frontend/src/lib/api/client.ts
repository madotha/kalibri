/**
 * Client for the Kalibri API, cut down from Gefuel's, built on the types generated from backend/openapi.json
 * (`./dev openapi` writes `schema.d.ts`; `./dev check` fails when it is stale).
 *
 * Same origin only (relative /api/v1 paths), JSON only, cookies sent by the browser. Errors arrive as
 * application/problem+json with a stable `code`; they are turned into a `Failure` the pages act on: 401 means
 * "sign in", 403 password_change_required means "change the password first", 403 second_factor_required "set up the
 * second factor first", 403 step_up_required "confirm the sign-in, then try again" (see `withStepUp`), 429 and 503
 * carry the seconds from Retry-After.
 */
import type { components } from './schema';

type Schemas = components['schemas'];
/** The signed-in user's account (`GET /api/v1/me`, and the answer to a sign-in). */
export type Me = Schemas['MeResponse'];
export type ColorMode = Schemas['ColorMode'];
export type LoginRequest = Schemas['LoginRequest'];
/** The answer to a right password when the account has a second factor: the code comes next. */
export type SecondFactorRequired = Schemas['SecondFactorRequired'];
/** The answer to the code step: the account, and how the code step went. */
export type TotpLoginResponse = Schemas['TotpLoginResponse'];
export type TotpStatus = Schemas['TotpStatus'];
/** Shown once while setting up the second factor: never stored by the page. */
export type TotpSetup = Schemas['TotpSetup'];
/** Shown once: never stored by the page. */
export type RecoveryCodes = Schemas['RecoveryCodes'];
export type StepUpRequest = Schemas['StepUpRequest'];
export type ChangePassword = Schemas['ChangePassword'];
/** The instance settings (admins only): the wizard and the administration. */
export type InstanceSettings = Schemas['InstanceSettings'];
export type UpdateInstanceSettings = Schemas['UpdateInstanceSettings'];
/** One of the user's sessions. */
export type SessionInfo = Schemas['SessionInfo'];
export type EndedSessions = Schemas['EndedSessions'];
export type AuditEntry = Schemas['AuditEntry'];
export type AuditPage = Schemas['AuditPage'];
export type FieldError = Schemas['FieldError'];
/** What the sign-in page offers (public): the provider's button, who may use the password form. */
export type SignInOptions = Schemas['SignInOptions'];
/** Single sign-on as the signed-in user sees it: the linked identities. */
export type SingleSignOn = Schemas['SingleSignOn'];
export type LinkedIdentity = Schemas['LinkedIdentity'];
/** Where the provider sends the browser back to after linking or a step-up. */
export type OidcReturn = Schemas['OidcReturn'];
export type PasswordLoginMode = Schemas['PasswordLoginMode'];
/** The provider's address the browser goes to next (a top-level navigation, never a fetch). */
export type AuthorizationRedirect = Schemas['AuthorizationRedirect'];
/** An open invitation in the admins' list. */
export type InvitationInfo = Schemas['InvitationInfo'];
/** A new invitation: its link is shown once, the server keeps only a hash of the token. */
export type CreatedInvitation = Schemas['CreatedInvitation'];
/** What the invitation page shows before the account is created (public). */
export type InvitationPreview = Schemas['InvitationPreview'];
/** Never kept in a draft: it holds the token and the password. */
export type AcceptInvitation = Schemas['AcceptInvitation'];
export type AcceptWithProvider = Schemas['AcceptWithProvider'];
/** An account as admins see it: sign-in methods and state, nothing of its inventory. */
export type AdminUserInfo = Schemas['AdminUserInfo'];
export type UserPage = Schemas['UserPage'];
/** Shown once after a reset: never stored by the page. */
export type OneTimePassword = Schemas['OneTimePassword'];
/** The recovery kit (admins): whether there is one, confirmed, and whether the keys are on the server. */
export type RecoveryKitStatus = Schemas['RecoveryKitStatus'];
/** A new recovery kit: shown once, kept in memory only, never in a draft or storage. */
export type RecoveryKit = Schemas['RecoveryKit'];

/** All lists of the inventory (categories, manufacturers, vendors, calibres, places, facilities), hidden entries included. */
export type Lists = Schemas['Lists'];
export type Category = Schemas['Category'];
export type Subcategory = Schemas['Subcategory'];
export type Manufacturer = Schemas['Manufacturer'];
export type Vendor = Schemas['Vendor'];
export type Calibre = Schemas['Calibre'];
export type Place = Schemas['Place'];
export type Facility = Schemas['Facility'];
export type ListName = Schemas['ListName'];
export type ItemKind = Schemas['ItemKind'];
export type VendorKind = Schemas['VendorKind'];
export type NewCategory = Schemas['NewCategory'];
export type UpdateCategory = Schemas['UpdateCategory'];
export type NewSubcategory = Schemas['NewSubcategory'];
export type UpdateSubcategory = Schemas['UpdateSubcategory'];
export type NewManufacturer = Schemas['NewManufacturer'];
export type UpdateManufacturer = Schemas['UpdateManufacturer'];
export type NewVendor = Schemas['NewVendor'];
export type UpdateVendor = Schemas['UpdateVendor'];
export type NewCalibre = Schemas['NewCalibre'];
export type UpdateCalibre = Schemas['UpdateCalibre'];
export type NewPlace = Schemas['NewPlace'];
export type UpdatePlace = Schemas['UpdatePlace'];
export type NewFacility = Schemas['NewFacility'];
export type UpdateFacility = Schemas['UpdateFacility'];
export type ListEntry = Category | Subcategory | Manufacturer | Vendor | Calibre | Place | Facility;

/** An item as lists and details show it: never a class A value, only whether one is stored (`has_…`). */
export type Item = Schemas['Item'];
/** A new item, or the whole item with `version`. Class A fields: left out they stay, null or blank clears them. */
export type ItemInput = Schemas['ItemInput'];
export type ItemList = Schemas['ItemList'];
export type ItemTotals = Schemas['ItemTotals'];
export type ItemStatus = Schemas['ItemStatus'];
export type Ownership = Schemas['Ownership'];
export type Condition = Schemas['Condition'];
export type DisposalKind = Schemas['DisposalKind'];
/** Class A values (buyer, remark) are never kept in a draft. */
export type DisposalInput = Schemas['DisposalInput'];
/** The class A values of one item: kept in memory only, for 30 seconds at most (src/lib/items/reveal.ts). */
export type ItemSensitive = Schemas['ItemSensitive'];
export type Revealed = Schemas['Revealed'];
export type SerialMatches = Schemas['SerialMatches'];
/** The accessories assigned to a weapon now, with the value as configured. */
export type ItemAccessories = Schemas['ItemAccessories'];
/** How much an item was used, and when (M2.5). */
export type ItemUsage = Schemas['ItemUsage'];
export type MountInput = Schemas['MountInput'];

/** Ammunition (M1.8): products, boxes, purchases and their ledger. */
export type AmmoType = Schemas['AmmoType'];
export type ProductDefects = Schemas['ProductDefects'];
export type DefectEntry = Schemas['DefectEntry'];
export type AmmoTypeInput = Schemas['AmmoTypeInput'];
export type AmmoStock = Schemas['AmmoStock'];
export type CalibreStock = Schemas['CalibreStock'];
export type AmmoBox = Schemas['AmmoBox'];
export type BoxDetail = Schemas['BoxDetail'];
export type BoxInput = Schemas['BoxInput'];
export type Movement = Schemas['Movement'];
export type MovementReason = Schemas['MovementReason'];
export type MovementInput = Schemas['MovementInput'];
export type LinePrice = Schemas['LinePrice'];
export type PurchaseLine = Schemas['PurchaseLine'];
export type PurchaseInput = Schemas['PurchaseInput'];
export type PurchaseDetail = Schemas['PurchaseDetail'];
export type StockCountInput = Schemas['StockCountInput'];
/** Shooting sessions (M2.2, M2.3): lines with a weapon and ammunition, booked out of the boxes. */
export type RangeSession = Schemas['RangeSession'];
export type SessionLine = Schemas['SessionLine'];
export type SessionSummary = Schemas['SessionSummary'];
export type SessionInput = Schemas['SessionInput'];
export type LineInput = Schemas['LineInput'];
/** The start page's numbers (M1.14): counts, values, stock per calibre, open tasks, the trash. No class A, no names. */
export type Overview = Schemas['Overview'];
export type KindCount = Schemas['KindCount'];
/** The statistics page (M4.1): cost per session and shot, shots per calibre and month, prices, reach. No names. */
export type Statistics = Schemas['Statistics'];
export type PricePoint = Schemas['PricePoint'];
export type CalibreReach = Schemas['CalibreReach'];
/** The items, boxes and sessions in the trash, the last deleted first. */
export type Trash = Schemas['Trash'];
export type TrashEmptied = Schemas['TrashEmptied'];
/** Events (Anlässe, M3): participants, cost lines and the settlement calculated from their sessions. */
export type Event = Schemas['Event'];
export type EventSummary = Schemas['EventSummary'];
export type EventInput = Schemas['EventInput'];
export type Participant = Schemas['Participant'];
export type CostLine = Schemas['CostLine'];
export type CostSection = Schemas['CostSection'];
export type CostSplit = Schemas['CostSplit'];
export type SettlementView = Schemas['SettlementView'];
/** Export (M1.10): what a file holds and in which format. */
export type TableFormat = Schemas['TableFormat'];
export type ItemsExport = Schemas['ItemsExport'];
export type TableExport = Schemas['TableExport'];
export type FullExport = Schemas['FullExport'];
export type SessionsExport = Schemas['SessionsExport'];
/** A file the server made: kept in memory until it is handed to the browser's download, never stored. */
export interface Download {
	blob: Blob;
	fileName: string;
}
/** Import (M1.13): the upload stays on the server; the page keeps the choices and sends them with every step. */
export type UploadInfo = Schemas['UploadInfo'];
export type SheetInfo = Schemas['SheetInfo'];
export type SheetKind = Schemas['SheetKind'];
export type ImportField = Schemas['Field'];
export type ImportList = Schemas['ImportList'];
export type ListChoice = Schemas['ListChoice'];
export type BoxChoice = Schemas['BoxChoice'];
export type PlanRequest = Schemas['PlanRequest'];
export type ImportPreview = Schemas['Preview'];
export type ListValue = Schemas['ListValue'];
export type ProductPreview = Schemas['ProductPreview'];
export type RowPreview = Schemas['RowPreview'];
export type ImportProblem = Schemas['RowProblem'];
export type ImportBatch = Schemas['Batch'];
/** Usage rows (M2.7): what becomes of each weapon and ammunition they name. */
export type WeaponAction = Schemas['WeaponAction'];
export type WeaponChoice = Schemas['WeaponChoice'];
export type WeaponPreview = Schemas['WeaponPreview'];
export type AmmoChoice = Schemas['AmmoChoice'];
export type AmmoPreview = Schemas['AmmoPreview'];
/** A box number the product has given already, with the box that has it (none: deleted for good). */
export type TakenNumber = Schemas['TakenNumber'];

/** The filter of the items list (all optional; `status` is `active` when not named). */
export interface ItemFilter {
	q?: string;
	category_id?: string;
	subcategory_id?: string;
	calibre_id?: string;
	kind?: ItemKind;
	status?: 'active' | 'disposed' | 'all';
	ownership?: Ownership;
	/** Only accessories that are on no weapon. */
	unassigned?: boolean;
	/** Only items an import made and nobody saved since ("zu ergänzen"). */
	to_complete?: boolean;
}

export type Failure =
	/** No (valid) session: go to the sign-in page. */
	| { kind: 'unauthorized'; code: string }
	/** The session may only change its password (and sign out). */
	| { kind: 'password_change_required' }
	/** The instance requires a second factor and the account has none yet: set it up first. */
	| { kind: 'second_factor_required' }
	/** The action needs a sign-in confirmed within the last 10 minutes. */
	| { kind: 'step_up_required' }
	/** 429 (rate limit, sign-in pause) or 503 (busy, unavailable); retry after `seconds` if known. */
	| { kind: 'retry'; status: number; code: string; seconds: number | null }
	/** 422 with the rejected fields. */
	| { kind: 'validation'; errors: FieldError[] }
	/**
	 * Any other answer, e.g. invalid_credentials, forbidden, cross_site, not_found, internal. `affectedUsers`: with
	 * users_without_single_sign_on, how many accounts break-glass would lock out.
	 */
	| {
			kind: 'problem';
			status: number;
			code: string;
			requestId: string | null;
			affectedUsers?: number;
			/** With box_number_taken. */
			taken?: TakenNumber[];
	  }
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

function takenOf(value: unknown[]): TakenNumber[] {
	return value
		.filter(isObject)
		.filter((t) => typeof t.box_no === 'number')
		.map((t) => ({
			box_no: t.box_no as number,
			box_id: typeof t.box_id === 'string' ? t.box_id : null
		}));
}

/** Maps an error answer (status, headers, parsed body or null) to a Failure. */
export function toFailure(status: number, headers: Headers, body: unknown): Failure {
	const problem = isObject(body) ? body : {};
	const code = typeof problem.code === 'string' ? problem.code : '';
	// invalid_credentials is a failed sign-in, not a missing session.
	if (status === 401 && code !== 'invalid_credentials') {
		return { kind: 'unauthorized', code: code || 'unauthorized' };
	}
	if (status === 403 && code === 'password_change_required') {
		return { kind: 'password_change_required' };
	}
	if (status === 403 && code === 'second_factor_required') {
		return { kind: 'second_factor_required' };
	}
	if (status === 403 && code === 'step_up_required') {
		return { kind: 'step_up_required' };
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
		requestId: typeof problem.request_id === 'string' ? problem.request_id : null,
		...(typeof problem.affected_users === 'number'
			? { affectedUsers: problem.affected_users }
			: {}),
		...(Array.isArray(problem.taken) ? { taken: takenOf(problem.taken) } : {})
	};
}

/** Where a failure sends the user, if anywhere. */
export function redirectFor(failure: Failure): '/login' | '/password' | '/second-factor' | null {
	switch (failure.kind) {
		case 'unauthorized':
			return '/login';
		case 'password_change_required':
			return '/password';
		case 'second_factor_required':
			return '/second-factor';
		default:
			return null;
	}
}

/** Field name to error code, for showing errors next to the inputs. */
export function fieldErrors(failure: Failure): Record<string, string> {
	if (failure.kind !== 'validation') return {};
	return Object.fromEntries(failure.errors.map((e) => [e.field, e.code]));
}

export type Fetch = typeof fetch;
type Method = 'GET' | 'POST' | 'PUT' | 'DELETE';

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

/** The file name of `Content-Disposition: attachment; filename="…"`; `fallback` without one. */
export function attachmentName(header: string | null, fallback: string): string {
	const match = /filename="([^"/\\]+)"/.exec(header ?? '');
	return match ? match[1] : fallback;
}

/**
 * A POST that answers with a file (an export). Errors are mapped as by `request`; the file is never cached
 * (`no-store`, and the service worker leaves /api alone).
 */
export async function download(
	path: `/api/v1/${string}`,
	body: unknown,
	fallbackName: string,
	fetchFn: Fetch = fetch
): Promise<Download> {
	if (!path.startsWith('/api/v1/') || path.includes('//')) {
		throw new Error(`not an API path: ${path}`);
	}
	let response: Response;
	try {
		response = await fetchFn(path, {
			method: 'POST',
			headers: { accept: '*/*', 'content-type': 'application/json' },
			body: JSON.stringify(body),
			credentials: 'same-origin',
			cache: 'no-store',
			redirect: 'error'
		});
	} catch {
		throw new ApiError({ kind: 'network' });
	}
	if (!response.ok) {
		let parsed: unknown = null;
		try {
			parsed = await response.json();
		} catch {
			// Not JSON: the status alone decides.
		}
		throw new ApiError(toFailure(response.status, response.headers, parsed));
	}
	let blob: Blob;
	try {
		blob = await response.blob();
	} catch {
		throw new ApiError({ kind: 'network' });
	}
	return {
		blob,
		fileName: attachmentName(response.headers.get('content-disposition'), fallbackName)
	};
}

/** Whether a sign-in answer asks for the second factor (status 202) rather than being the account. */
export function needsSecondFactor(
	answer: Me | SecondFactorRequired
): answer is SecondFactorRequired {
	return 'second_factor' in answer;
}

const sessionPath = (id: string) => `/api/v1/me/sessions/${encodeURIComponent(id)}` as const;
const auditQuery = (before?: string) => (before ? `?before=${encodeURIComponent(before)}` : '');
const identityPath = (id: string) => `/api/v1/me/oidc/${encodeURIComponent(id)}` as const;
const invitationPath = (id: string) =>
	`/api/v1/admin/invitations/${encodeURIComponent(id)}` as const;
const listPath = (list: ListName, id: string) =>
	`/api/v1/lists/${list}/${encodeURIComponent(id)}` as const;
const entryPath = (list: ListName, id: string) =>
	`/api/v1/lists/entries/${list}/${encodeURIComponent(id)}` as const;
const itemPath = (id: string, rest = '') =>
	`/api/v1/items/${encodeURIComponent(id)}${rest}` as const;
const typePath = (id: string, rest = '') =>
	`/api/v1/ammo/types/${encodeURIComponent(id)}${rest}` as const;
const boxPath = (id: string, rest = '') =>
	`/api/v1/ammo/boxes/${encodeURIComponent(id)}${rest}` as const;
const rangePath = (id: string, rest = '') =>
	`/api/v1/range-sessions/${encodeURIComponent(id)}${rest}` as const;
const eventPath = (id: string, rest = '') =>
	`/api/v1/events/${encodeURIComponent(id)}${rest}` as const;
const uploadPath = (id: string, rest = '') =>
	`/api/v1/import/uploads/${encodeURIComponent(id)}${rest}` as const;
const userPath = (id: string, rest: string) =>
	`/api/v1/admin/users/${encodeURIComponent(id)}/${rest}` as const;

/** The endpoints the app uses. */
export const api = {
	me: (fetchFn?: Fetch) => request<Me>('GET', '/api/v1/me', undefined, fetchFn),
	/** Public: whether to show the single sign-on button and for whom the password form is. */
	signInOptions: (fetchFn?: Fetch) =>
		request<SignInOptions>('GET', '/api/v1/auth/options', undefined, fetchFn),
	/** Starts a sign-in through the identity provider: go to `authorization_url` next. */
	oidcStart: () => request<AuthorizationRedirect>('POST', '/api/v1/auth/oidc/start'),
	oidcStatus: () => request<SingleSignOn>('GET', '/api/v1/me/oidc'),
	/** Starts linking an identity (needs the step-up): go to `authorization_url` next. */
	oidcLink: (returnTo: OidcReturn = 'security') =>
		request<AuthorizationRedirect>('POST', '/api/v1/me/oidc/link', { return_to: returnTo }),
	/** Starts confirming the sign-in at the provider: go to `authorization_url` next. */
	oidcStepUp: (returnTo: OidcReturn = 'security') =>
		request<AuthorizationRedirect>('POST', '/api/v1/me/oidc/step-up', { return_to: returnTo }),
	oidcUnlink: (id: string) => request<void>('DELETE', identityPath(id)),
	login: (body: LoginRequest) =>
		request<Me | SecondFactorRequired>('POST', '/api/v1/auth/login', body),
	/** The code step of the sign-in: a code from the app or a recovery code. */
	loginTotp: (code: string) => request<TotpLoginResponse>('POST', '/api/v1/auth/totp', { code }),
	logout: () => request<void>('POST', '/api/v1/auth/logout'),
	sessions: () => request<SessionInfo[]>('GET', '/api/v1/me/sessions'),
	endSession: (id: string) => request<void>('DELETE', sessionPath(id)),
	endOtherSessions: () => request<EndedSessions>('POST', '/api/v1/me/sessions/end-others'),
	/** The own audit log, newest first, 50 a page; `before` is the `next_cursor` of the page before. */
	ownAudit: (before?: string) => request<AuditPage>('GET', `/api/v1/me/audit${auditQuery(before)}`),
	/** The instance's audit log for admins (account and instance entries of everyone). */
	instanceAudit: (before?: string) =>
		request<AuditPage>('GET', `/api/v1/admin/audit${auditQuery(before)}`),
	/** Ends every session of the account and answers with the cookie of a new one for this browser. */
	changePassword: (body: ChangePassword) => request<void>('POST', '/api/v1/me/password', body),
	/** Confirms the sign-in for the next 10 minutes (password, and a code when a second factor is set up). */
	stepUp: (body: StepUpRequest) => request<void>('POST', '/api/v1/me/step-up', body),
	totpStatus: () => request<TotpStatus>('GET', '/api/v1/me/totp'),
	totpSetup: () => request<TotpSetup>('POST', '/api/v1/me/totp/setup'),
	totpConfirm: (code: string) =>
		request<RecoveryCodes>('POST', '/api/v1/me/totp/confirm', { code }),
	totpDisable: () => request<void>('POST', '/api/v1/me/totp/disable'),
	renewRecoveryCodes: () => request<RecoveryCodes>('POST', '/api/v1/me/totp/recovery-codes'),
	instanceSettings: () => request<InstanceSettings>('GET', '/api/v1/admin/instance'),
	updateInstanceSettings: (body: UpdateInstanceSettings) =>
		request<InstanceSettings>('PUT', '/api/v1/admin/instance', body),
	/** Refused (409 recovery_kit_unconfirmed) until an admin confirmed the recovery kit. */
	completeSetup: () => request<InstanceSettings>('POST', '/api/v1/admin/setup/complete'),
	recoveryKitStatus: () => request<RecoveryKitStatus>('GET', '/api/v1/admin/recovery-kit'),
	/** Needs the step-up; replaces the earlier kit. */
	createRecoveryKit: () => request<RecoveryKit>('POST', '/api/v1/admin/recovery-kit'),
	confirmRecoveryKit: () =>
		request<RecoveryKitStatus>('POST', '/api/v1/admin/recovery-kit/confirm'),
	setSecondFactorRequired: (required: boolean) =>
		request<InstanceSettings>('PUT', '/api/v1/admin/instance/second-factor', {
			require_second_factor: required
		}),
	/** `confirm`: switch to break-glass although users without a linked identity are then locked out. */
	setPasswordLogin: (mode: PasswordLoginMode, confirm = false) =>
		request<InstanceSettings>('PUT', '/api/v1/admin/instance/password-login', {
			password_login: mode,
			confirm
		}),
	/** Admins: every open invitation, newest first. */
	invitations: () => request<InvitationInfo[]>('GET', '/api/v1/admin/invitations'),
	/** Admins (needs the step-up): a new link, valid once for 7 days. */
	createInvitation: (note: string) =>
		request<CreatedInvitation>('POST', '/api/v1/admin/invitations', { note: note.trim() || null }),
	revokeInvitation: (id: string) => request<void>('DELETE', invitationPath(id)),
	/** Public: whether the invitation's link works, and by whom it is. */
	checkInvitation: (token: string) =>
		request<InvitationPreview>('POST', '/api/v1/invitations/check', { token }),
	/** Public: creates the account with a password and signs it in. */
	acceptInvitation: (body: AcceptInvitation) =>
		request<Me>('POST', '/api/v1/invitations/accept', body),
	/** Public: creates the account through the identity provider: go to `authorization_url` next. */
	acceptInvitationWithProvider: (body: AcceptWithProvider) =>
		request<AuthorizationRedirect>('POST', '/api/v1/invitations/accept/oidc', body),
	/** Admins: the accounts in username order, a page at a time. */
	users: (after: string | null = null) =>
		request<UserPage>(
			'GET',
			after === null
				? '/api/v1/admin/users'
				: `/api/v1/admin/users?after=${encodeURIComponent(after)}`
		),
	/** Admins (needs the step-up); disabling ends every session of the account. */
	setUserDisabled: (id: string, disabled: boolean) =>
		request<void>('PUT', userPath(id, 'disabled'), { disabled }),
	setUserAdmin: (id: string, isAdmin: boolean) =>
		request<void>('PUT', userPath(id, 'admin'), { is_admin: isAdmin }),
	resetUserPassword: (id: string) =>
		request<OneTimePassword>('POST', userPath(id, 'password-reset')),
	resetUserTotp: (id: string) => request<void>('DELETE', userPath(id, 'totp')),
	lists: () => request<Lists>('GET', '/api/v1/lists'),
	createCategory: (body: NewCategory) =>
		request<Category>('POST', '/api/v1/lists/categories', body),
	createSubcategory: (body: NewSubcategory) =>
		request<Subcategory>('POST', '/api/v1/lists/subcategories', body),
	createManufacturer: (body: NewManufacturer) =>
		request<Manufacturer>('POST', '/api/v1/lists/manufacturers', body),
	createVendor: (body: NewVendor) => request<Vendor>('POST', '/api/v1/lists/vendors', body),
	createCalibre: (body: NewCalibre) => request<Calibre>('POST', '/api/v1/lists/calibres', body),
	createPlace: (body: NewPlace) => request<Place>('POST', '/api/v1/lists/places', body),
	createFacility: (body: NewFacility) =>
		request<Facility>('POST', '/api/v1/lists/facilities', body),
	updateCategory: (id: string, body: UpdateCategory) =>
		request<Category>('PUT', listPath('categories', id), body),
	updateSubcategory: (id: string, body: UpdateSubcategory) =>
		request<Subcategory>('PUT', listPath('subcategories', id), body),
	updateManufacturer: (id: string, body: UpdateManufacturer) =>
		request<Manufacturer>('PUT', listPath('manufacturers', id), body),
	updateVendor: (id: string, body: UpdateVendor) =>
		request<Vendor>('PUT', listPath('vendors', id), body),
	updateCalibre: (id: string, body: UpdateCalibre) =>
		request<Calibre>('PUT', listPath('calibres', id), body),
	updatePlace: (id: string, body: UpdatePlace) =>
		request<Place>('PUT', listPath('places', id), body),
	updateFacility: (id: string, body: UpdateFacility) =>
		request<Facility>('PUT', listPath('facilities', id), body),
	/** Refused (409 in_use) while something refers to the entry. */
	deleteEntry: (list: ListName, id: string) => request<void>('DELETE', entryPath(list, id)),
	/** Everything that refers to `id` refers to `into` afterwards; `id` is gone. */
	mergeEntry: (list: ListName, id: string, into: string) =>
		request<void>('POST', `${entryPath(list, id)}/merge`, { into_id: into }),
	/** The items of the filter with their totals; class A only as `has_…`. */
	items: (filter: ItemFilter = {}) => {
		const query = new URLSearchParams(
			Object.entries(filter)
				.filter(([, value]) => Boolean(value))
				.map(([name, value]) => [name, String(value)])
		).toString();
		return request<ItemList>('GET', query ? `/api/v1/items?${query}` : '/api/v1/items');
	},
	item: (id: string) => request<Item>('GET', itemPath(id)),
	itemUsage: (id: string) => request<ItemUsage>('GET', itemPath(id, '/usage')),
	createItem: (body: ItemInput) => request<Item>('POST', '/api/v1/items', body),
	/** Refused (409 version_conflict) when the item changed since `body.version` was read. */
	updateItem: (id: string, body: ItemInput) => request<Item>('PUT', itemPath(id), body),
	/** Into the trash, for 30 days. */
	deleteItem: (id: string) => request<void>('DELETE', itemPath(id)),
	restoreItem: (id: string) => request<Item>('POST', itemPath(id, '/restore')),
	dispose: (id: string, body: DisposalInput) =>
		request<Item>('PUT', itemPath(id, '/disposal'), body),
	undoDisposal: (id: string) => request<Item>('DELETE', itemPath(id, '/disposal')),
	/** The class A values of one item (`no-store`, 30 a minute). Never kept beyond the moment they are shown. */
	itemSensitive: (id: string) => request<ItemSensitive>('GET', itemPath(id, '/sensitive')),
	/** Items with this full serial number: in the body, never in a URL that a log or the history keeps. */
	accessories: (id: string) => request<ItemAccessories>('GET', itemPath(id, '/accessories')),
	/** Assigns or moves; refused (409 mount_changed) when it is not on `from_host_id` any more. */
	mount: (id: string, body: MountInput) => request<Item>('PUT', itemPath(id, '/mount'), body),
	/** Ends the assignment to `hostId` on `on`. */
	unmount: (id: string, hostId: string, on: string) =>
		request<Item>(
			'DELETE',
			itemPath(id, `/mount?${new URLSearchParams({ host_id: hostId, on }).toString()}`)
		),
	serialSearch: (serialNumber: string) =>
		request<SerialMatches>('POST', '/api/v1/items/serial-search', {
			serial_number: serialNumber
		}),
	/** Shooting sessions, newest first. */
	rangeSessions: () => request<SessionSummary[]>('GET', '/api/v1/range-sessions'),
	rangeSession: (id: string) => request<RangeSession>('GET', rangePath(id)),
	/** With a `client_id` that saved a session before, the answer is that session. */
	createRangeSession: (body: SessionInput) =>
		request<RangeSession>('POST', '/api/v1/range-sessions', body),
	/** Refused (409 version_conflict) when the session changed since `body.version` was read. */
	updateRangeSession: (id: string, body: SessionInput) =>
		request<RangeSession>('PUT', rangePath(id), body),
	/** Into the trash for 30 days; its rounds go back into the boxes. */
	deleteRangeSession: (id: string) => request<void>('DELETE', rangePath(id)),
	restoreRangeSession: (id: string) => request<RangeSession>('POST', rangePath(id, '/restore')),
	/** Needs the step-up. */
	deleteTrashedSession: (id: string) =>
		request<void>('DELETE', `/api/v1/trash/sessions/${encodeURIComponent(id)}`),
	ammoStock: () => request<AmmoStock>('GET', '/api/v1/ammo/stock'),
	ammoTypes: () => request<AmmoType[]>('GET', '/api/v1/ammo/types'),
	ammoType: (id: string) => request<AmmoType>('GET', typePath(id)),
	/** Defective rounds of the product: from sessions and boxes not in the trash, newest first. */
	ammoTypeDefects: (id: string) => request<ProductDefects>('GET', typePath(id, '/defects')),
	createAmmoType: (body: AmmoTypeInput) => request<AmmoType>('POST', '/api/v1/ammo/types', body),
	updateAmmoType: (id: string, body: AmmoTypeInput) => request<AmmoType>('PUT', typePath(id), body),
	/** Refused (409 in_use) while it has a box, also one in the trash. */
	deleteAmmoType: (id: string) => request<void>('DELETE', typePath(id)),
	/** `id` goes; its boxes belong to `into` afterwards. */
	mergeAmmoType: (id: string, into: string) =>
		request<AmmoType>('POST', typePath(id, '/merge'), { into_id: into }),
	/** One adjustment per box that differs, all or nothing (409 stock_changed). */
	stockCount: (id: string, body: StockCountInput) =>
		request<AmmoBox[]>('POST', typePath(id, '/stock-count'), body),
	createPurchase: (body: PurchaseInput) =>
		request<PurchaseDetail>('POST', '/api/v1/ammo/purchases', body),
	purchase: (id: string) =>
		request<PurchaseDetail>('GET', `/api/v1/ammo/purchases/${encodeURIComponent(id)}`),
	/** Oldest first; boxes with rounds left unless `state` says otherwise. */
	ammoBoxes: (filter: { ammo_type_id?: string; state?: 'stock' | 'empty' | 'all' } = {}) => {
		const query = new URLSearchParams(filter).toString();
		return request<AmmoBox[]>('GET', query ? `/api/v1/ammo/boxes?${query}` : '/api/v1/ammo/boxes');
	},
	ammoBox: (id: string) => request<BoxDetail>('GET', boxPath(id)),
	updateAmmoBox: (id: string, body: BoxInput) => request<BoxDetail>('PUT', boxPath(id), body),
	trashAmmoBox: (id: string) => request<void>('DELETE', boxPath(id)),
	restoreAmmoBox: (id: string) => request<BoxDetail>('POST', boxPath(id, '/restore')),
	bookMovement: (id: string, body: MovementInput) =>
		request<BoxDetail>('POST', boxPath(id, '/movements'), body),
	overview: () => request<Overview>('GET', '/api/v1/overview'),
	/** A year, or the 12 months up to `today` (the browser's day, which the reach ends on too). */
	statistics: (query: { year?: number; today: string }) => {
		const params = new URLSearchParams({ today: query.today });
		if (query.year !== undefined) params.set('year', String(query.year));
		return request<Statistics>('GET', `/api/v1/statistics?${params}`);
	},
	/** Events, newest first. */
	events: () => request<EventSummary[]>('GET', '/api/v1/events'),
	event: (id: string) => request<Event>('GET', eventPath(id)),
	/** With a `client_id` that made an event before, the answer is that event. */
	createEvent: (body: EventInput) => request<Event>('POST', '/api/v1/events', body),
	/** The whole editable event; 409 version_conflict when it changed since `body.version`. */
	updateEvent: (id: string, body: EventInput) => request<Event>('PUT', eventPath(id), body),
	/** Into the trash: only a draft without sessions. */
	deleteEvent: (id: string) => request<void>('DELETE', eventPath(id)),
	restoreEvent: (id: string) => request<Event>('POST', eventPath(id, '/restore')),
	finaliseEvent: (id: string, version: number) =>
		request<Event>('POST', eventPath(id, '/finalise'), { version }),
	reopenEvent: (id: string, version: number) =>
		request<Event>('POST', eventPath(id, '/reopen'), { version }),
	setPaid: (id: string, participant: string, paid: boolean, version: number) =>
		request<Event>('PUT', eventPath(id, `/participants/${encodeURIComponent(participant)}/paid`), {
			paid,
			version
		}),
	/** Names of earlier events, the most recent first. */
	participantNames: () => request<string[]>('GET', '/api/v1/events/participant-names'),
	deleteTrashedEvent: (id: string) =>
		request<void>('DELETE', `/api/v1/trash/events/${encodeURIComponent(id)}`),
	trash: () => request<Trash>('GET', '/api/v1/trash'),
	/** Deleting for good needs the step-up and is audited; only what is in the trash goes. */
	emptyTrash: () => request<TrashEmptied>('DELETE', '/api/v1/trash'),
	deleteTrashedItem: (id: string) =>
		request<void>('DELETE', `/api/v1/trash/items/${encodeURIComponent(id)}`),
	deleteTrashedBox: (id: string) =>
		request<void>('DELETE', `/api/v1/trash/boxes/${encodeURIComponent(id)}`),
	/** Import: upload, preview, commit and undo need the step-up. `content` is the file in base64. */
	uploadImport: (body: Schemas['UploadRequest']) =>
		request<UploadInfo>('POST', '/api/v1/import/uploads', body),
	discardImport: (id: string) => request<void>('DELETE', uploadPath(id)),
	previewImport: (id: string, body: PlanRequest) =>
		request<ImportPreview>('POST', uploadPath(id, '/preview'), body),
	commitImport: (id: string, body: PlanRequest) =>
		request<ImportBatch>('POST', uploadPath(id, '/commit'), body),
	importBatches: () => request<ImportBatch[]>('GET', '/api/v1/import/batches'),
	undoImport: (id: string) =>
		request<ImportBatch>('POST', `/api/v1/import/batches/${encodeURIComponent(id)}/undo`),
	/** Exports: each needs the step-up and is audited. */
	exportItems: (body: ItemsExport) =>
		download('/api/v1/export/items', body, `kalibri-items.${body.format}`),
	exportAmmoBoxes: (body: TableExport) =>
		download('/api/v1/export/ammo-boxes', body, `kalibri-ammunition.${body.format}`),
	exportMovements: (body: TableExport) =>
		download('/api/v1/export/movements', body, `kalibri-movements.${body.format}`),
	exportSessions: (body: SessionsExport) =>
		download('/api/v1/export/range-sessions', body, `kalibri-sessions.${body.format}`),
	exportAll: (body: FullExport) => download('/api/v1/export/all', body, 'kalibri-all.json')
};

/**
 * Sends the browser to the identity provider. A top-level navigation, so the provider's page (and its
 * Content-Security-Policy) replaces the app; only https addresses, or http on a loopback address in development.
 */
export function goToProvider(
	redirect: AuthorizationRedirect,
	assign: (url: string) => void = (url) => location.assign(url)
): void {
	const url = new URL(redirect.authorization_url);
	const loopback = ['localhost', '127.0.0.1', '[::1]'].includes(url.hostname);
	if (url.protocol !== 'https:' && !(url.protocol === 'http:' && loopback)) {
		throw new ApiError({ kind: 'problem', status: 0, code: 'oidc_unavailable', requestId: null });
	}
	assign(url.href);
}
