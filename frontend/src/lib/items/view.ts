import type {
	Condition,
	DisposalKind,
	Item,
	ItemInput,
	ItemKind,
	Lists,
	Ownership
} from '#lib/api/client.ts';
import { decimalText, rappenOf, rappenText } from '#lib/number.ts';
import { m } from '#lib/paraglide/messages.js';

/** The kinds whose items have calibres (concept/data-model.md 3). */
export const hasCalibres = (kind: ItemKind | null | undefined): boolean =>
	kind === 'shooting' || kind === 'accessory';

/**
 * How an item is named: manufacturer and model, with its own label in front. In discreet mode only the label, or the
 * model when there is none (concept/flows.md 8).
 */
export function itemName(item: Item, lists: Lists | null, discreet: boolean): string {
	if (discreet) return item.label || item.model;
	const maker = lists?.manufacturers.find((x) => x.id === item.manufacturer_id)?.name;
	return [maker, item.model].filter(Boolean).join(' ');
}

const nameOf = (entries: { id: string; name: string }[] | undefined, id: string | null) =>
	entries?.find((entry) => entry.id === id)?.name;

/** "Pistole · 9mm Luger, .22 LR": what a row says below the name. */
export function itemDetail(item: Item, lists: Lists | null): string {
	const sub = nameOf(lists?.subcategories, item.subcategory_id ?? null);
	const calibres = item.calibre_ids
		.map((id) => nameOf(lists?.calibres, id))
		.filter(Boolean)
		.join(', ');
	return [sub, calibres].filter(Boolean).join(' · ');
}

export interface Group {
	/** A category's ID, or `borrowed` and `archive`. */
	key: string;
	title: string;
	items: Item[];
}

/**
 * Grouping by Art in the order of the lists, then "Leihwaffen" (borrowed, active) and "Archiv" (disposed) as groups of
 * their own (concept/flows.md 5.2). Empty groups are left out.
 */
export function groupItems(items: Item[], lists: Lists | null): Group[] {
	const categories = lists?.categories.filter((c) => c.scope === 'item') ?? [];
	const groups: Group[] = categories.map((c) => ({ key: c.id, title: c.name, items: [] }));
	const borrowed: Group = { key: 'borrowed', title: m.items_group_borrowed(), items: [] };
	const archive: Group = { key: 'archive', title: m.items_group_archive(), items: [] };
	for (const item of items) {
		if (item.status === 'disposed') archive.items.push(item);
		else if (item.ownership === 'borrowed') borrowed.items.push(item);
		else {
			let group = groups.find((g) => g.key === item.category_id);
			if (!group) {
				group = { key: item.category_id, title: m.items_group_other(), items: [] };
				groups.push(group);
			}
			group.items.push(item);
		}
	}
	return [...groups, borrowed, archive].filter((group) => group.items.length > 0);
}

export type Sort = 'name' | 'date' | 'price' | 'used' | 'rounds';

/** Sorted within the groups; the server answers by manufacturer and model. Newest, dearest, last used and most shot first. */
export function sortItems(items: Item[], sort: Sort, name: (item: Item) => string): Item[] {
	const byName = (a: Item, b: Item) => name(a).localeCompare(name(b), 'de-CH');
	const later = <T>(x: T | null | undefined, y: T | null | undefined) =>
		x == null ? (y == null ? 0 : 1) : y == null ? -1 : x < y ? 1 : x > y ? -1 : 0;
	return [...items].sort((a, b) => {
		if (sort === 'date') return later(a.purchase_date, b.purchase_date) || byName(a, b);
		if (sort === 'price') return later(a.paid_price_rappen, b.paid_price_rappen) || byName(a, b);
		if (sort === 'used') return later(a.last_used, b.last_used) || byName(a, b);
		if (sort === 'rounds') return b.round_count - a.round_count || byName(a, b);
		return byName(a, b);
	});
}

/**
 * The item form as text (src/lib/draft.svelte.ts keeps it), without class A: the serial number, notes and lender are
 * held apart, in memory only. Yes/no as `yes` and `no`, calibres as IDs joined by commas, money as typed.
 */
export interface ItemValues extends Record<string, string> {
	version: string;
	category_id: string;
	subcategory_id: string;
	manufacturer_id: string;
	model: string;
	description: string;
	label: string;
	quantity: string;
	calibre_ids: string;
	condition: string;
	ownership: string;
	round_count_start: string;
	history_unknown: string;
	prep_rate: string;
	purchase_date: string;
	vendor_id: string;
	list_price: string;
	paid_price: string;
	purchase_url: string;
	article_no: string;
	/** A new accessory only: the weapon it is assigned to at once. */
	mount_host_id: string;
}

/** The class A fields of the form: never in `ItemValues`, never in a draft. */
export interface ItemSecrets {
	serial_number: string;
	notes: string;
	lender: string;
}

export function itemValues(item: Item | null): ItemValues {
	return {
		version: String(item?.version ?? 0),
		category_id: item?.category_id ?? '',
		subcategory_id: item?.subcategory_id ?? '',
		manufacturer_id: item?.manufacturer_id ?? '',
		model: item?.model ?? '',
		description: item?.description ?? '',
		label: item?.label ?? '',
		quantity: String(item?.quantity ?? 1),
		calibre_ids: (item?.calibre_ids ?? []).join(','),
		condition: item?.condition ?? '',
		ownership: item?.ownership ?? 'own',
		round_count_start: String(item?.round_count_start ?? 0),
		history_unknown: item?.history_unknown ? 'yes' : 'no',
		prep_rate: rappenText(item?.prep_rate_rappen),
		purchase_date: item?.purchase_date ?? '',
		vendor_id: item?.vendor_id ?? '',
		list_price: rappenText(item?.list_price_rappen),
		paid_price: rappenText(item?.paid_price_rappen),
		purchase_url: item?.purchase_url ?? '',
		article_no: item?.article_no ?? '',
		mount_host_id: ''
	};
}

/** "Save and next" keeps the Art, the vendor and the date (concept/flows.md 5.1). */
export function nextValues(saved: ItemValues): ItemValues {
	return {
		...itemValues(null),
		category_id: saved.category_id,
		vendor_id: saved.vendor_id,
		purchase_date: saved.purchase_date
	};
}

/** A whole number typed (apostrophes and spaces allowed), or undefined when it is none. */
export function wholeOf(typed: string): number | undefined {
	const text = decimalText(typed);
	return text !== null && /^\d{1,9}$/.test(text) ? Number(text) : undefined;
}

export interface Built {
	input: ItemInput;
	/** Fields the form could not read: field name to error code, as the server would name them. */
	errors: Record<string, string>;
}

/**
 * The request from the form. Class A fields: `undefined` in `secrets` leaves them out (kept as stored), text replaces
 * them, an empty text clears them. The lender only for a borrowed item (the server clears it for an own one).
 */
export function itemInput(
	values: ItemValues,
	secrets: Partial<ItemSecrets>,
	kind: ItemKind | null,
	isNew: boolean
): Built {
	const errors: Record<string, string> = {};
	const text = (value: string) => (value.trim() === '' ? null : value.trim());
	const money = (field: string, typed: string) => {
		if (typed.trim() === '') return null;
		const rappen = rappenOf(typed);
		if (rappen === null) errors[field] = 'invalid';
		return rappen;
	};
	const whole = (field: string, typed: string, fallback: number) => {
		if (typed.trim() === '') return fallback;
		const number = wholeOf(typed);
		if (number === undefined) errors[field] = 'invalid';
		return number ?? fallback;
	};
	const ownership = values.ownership as Ownership;
	const input: ItemInput = {
		category_id: values.category_id,
		subcategory_id: text(values.subcategory_id),
		manufacturer_id: text(values.manufacturer_id),
		model: values.model.trim(),
		description: text(values.description),
		label: text(values.label),
		quantity: whole('quantity', values.quantity, 1),
		calibre_ids: hasCalibres(kind) ? values.calibre_ids.split(',').filter(Boolean) : [],
		condition: (text(values.condition) as Condition | null) ?? null,
		ownership,
		round_count_start: whole('round_count_start', values.round_count_start, 0),
		history_unknown: values.history_unknown === 'yes',
		prep_rate_rappen: money('prep_rate_rappen', values.prep_rate),
		purchase_date: text(values.purchase_date),
		// For a borrowed item the form hides these; what was typed before stays as it is, nothing is lost unseen.
		vendor_id: text(values.vendor_id),
		list_price_rappen: money('list_price_rappen', values.list_price),
		paid_price_rappen: money('paid_price_rappen', values.paid_price),
		purchase_url: text(values.purchase_url),
		article_no: text(values.article_no)
	};
	if (!isNew) input.version = Number(values.version);
	// From the purchase date, or from today (concept/data-model.md 3).
	if (isNew && kind === 'accessory' && values.mount_host_id) {
		input.mount = { host_id: values.mount_host_id, on: text(values.purchase_date) ?? today() };
	}
	if (!input.category_id) errors.category_id = 'required';
	if (!input.model) errors.model = 'required';
	for (const field of ['serial_number', 'notes'] as const) {
		const value = secrets[field];
		if (value !== undefined) input[field] = value.trim();
	}
	if (ownership === 'borrowed' && secrets.lender !== undefined) {
		input.lender = secrets.lender.trim();
	}
	return { input, errors };
}

export const DISPOSAL_KINDS: DisposalKind[] = [
	'sold',
	'given',
	'returned',
	'handed_in',
	'destroyed',
	'lost',
	'stolen'
];

export const disposalLabel = (kind: DisposalKind): string =>
	({
		sold: m.items_disposal_sold,
		given: m.items_disposal_given,
		returned: m.items_disposal_returned,
		handed_in: m.items_disposal_handed_in,
		destroyed: m.items_disposal_destroyed,
		lost: m.items_disposal_lost,
		stolen: m.items_disposal_stolen
	})[kind]();

/** Today on this device, for date fields. */
export function today(now: Date = new Date()): string {
	const pad = (n: number) => String(n).padStart(2, '0');
	return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}
