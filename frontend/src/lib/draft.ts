/**
 * Drafts: what is typed into a form, kept on this device until it is saved, discarded or the user signs out
 * (concept/security-and-privacy.md 6). One per user and form, so nobody reads another account's. Only text fields, and
 * never a password or a class A value: a field whose name contains "password", or that is named like a class A field
 * of the API (serial number, notes, lender, buyer, remark), is not stored, whatever the form asks. Without storage
 * (private window, full disk) the form works as before, only without the draft. Forms use it through `FormDraft`
 * (draft.svelte.ts).
 */
export type DraftValues = Record<string, string>;

const PREFIX = 'kalibri.draft.';
const keyOf = (user: string, form: string) => `${PREFIX}${user}.${form}`;

/**
 * The class A fields as forms and the API name them (concept/security-and-privacy.md 4.3): typed into a form, they stay
 * in memory and must be typed again after a reload.
 */
export const CLASS_A_FIELDS: readonly string[] = [
	'serial_number',
	'notes',
	'lender',
	'buyer',
	'remark',
	'disposal_buyer',
	'disposal_note'
];

/** Fields that never reach the device's storage. */
const secret = (field: string) => /password/i.test(field) || CLASS_A_FIELDS.includes(field);

type Store = Pick<Storage, 'getItem' | 'setItem' | 'removeItem' | 'key' | 'length'>;

function store(): Store | null {
	try {
		return localStorage ?? null;
	} catch {
		return null;
	}
}

const isObject = (value: unknown): value is Record<string, unknown> =>
	typeof value === 'object' && value !== null && !Array.isArray(value);

/** What may be stored of `values`: the text fields, without secrets. */
export function storable(values: Record<string, unknown>): DraftValues {
	return Object.fromEntries(
		Object.entries(values).filter(
			(entry): entry is [string, string] => typeof entry[1] === 'string' && !secret(entry[0])
		)
	);
}

/** The draft over the empty form: only fields the form has, of the same kind; null when there is none. */
export function readDraft<Values extends DraftValues>(
	user: string,
	form: string,
	empty: Values
): Values | null {
	try {
		const stored: unknown = JSON.parse(store()?.getItem(keyOf(user, form)) ?? 'null');
		if (!isObject(stored)) return null;
		const known = Object.entries(storable(stored)).filter(([field]) => field in empty);
		return { ...empty, ...Object.fromEntries(known) };
	} catch {
		return null;
	}
}

/** Whether something typed into this form is kept and not saved yet. */
export function hasDraft(user: string, form: string): boolean {
	try {
		return (store()?.getItem(keyOf(user, form)) ?? null) !== null;
	} catch {
		return false;
	}
}

/** Keeps the form's text fields; false when the device does not store them. */
export function writeDraft(user: string, form: string, values: Record<string, unknown>): boolean {
	try {
		const to = store();
		to?.setItem(keyOf(user, form), JSON.stringify(storable(values)));
		return to !== null;
	} catch {
		return false;
	}
}

/** Saved or discarded: the draft goes. */
export function dropDraft(user: string, form: string): void {
	try {
		store()?.removeItem(keyOf(user, form));
	} catch {
		// Nothing was stored then.
	}
}

/** Signing out: no draft stays. With `except` (the user who signed in) only the drafts of other accounts go. */
export function dropDrafts(except?: string): void {
	const from = store();
	if (from === null) return;
	try {
		const keys = Array.from({ length: from.length }, (_, i) => from.key(i) ?? '');
		for (const key of keys) {
			if (!key.startsWith(PREFIX)) continue;
			if (except === undefined || !key.startsWith(`${PREFIX}${except}.`)) from.removeItem(key);
		}
	} catch {
		// Nothing can be stored either, then.
	}
}
