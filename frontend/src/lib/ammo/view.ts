import type {
	AmmoBox,
	AmmoType,
	LinePrice,
	Lists,
	MovementReason,
	PurchaseInput,
	PurchaseLine
} from '#lib/api/client.ts';
import { boxPrice, MAX_COUNT, pricePerRound, split, total } from '#lib/calc/money.ts';
import {
	decimalText,
	millisOf,
	millisText,
	rappenOf,
	rappenText,
	formatCount
} from '#lib/number.ts';
import { m } from '#lib/paraglide/messages.js';

/** The most boxes of one purchase and lines of it (backend/crates/kalibri/src/api/ammo_boxes.rs). */
export const BOXES_MAX = 1000;
export const LINES_MAX = 20;

const nameOf = (entries: { id: string; name: string }[] | undefined, id: string) =>
	entries?.find((entry) => entry.id === id)?.name ?? '';

export const calibreName = (lists: Lists | null, id: string): string => nameOf(lists?.calibres, id);

/** "Brand Description". */
export const productName = (type: AmmoType, lists: Lists | null): string =>
	[nameOf(lists?.manufacturers, type.manufacturer_id), type.name].filter(Boolean).join(' ');

/** A product as the picker offers it: "Brand Description · Calibre", found by any order of them. */
export function productOption(type: AmmoType, lists: Lists) {
	const brand = nameOf(lists.manufacturers, type.manufacturer_id);
	const calibre = lists.calibres.find((c) => c.id === type.calibre_id);
	const calibres = calibre ? [calibre.name, ...calibre.aliases] : [];
	return {
		id: type.id,
		label: `${productName(type, lists)} · ${calibre?.name ?? ''}`,
		aliases: [
			type.name,
			...calibres.map((c) => `${brand} ${c} ${type.name}`),
			...calibres.map((c) => `${c} ${brand} ${type.name}`)
		]
	};
}

/** "#65" or "#65 bis #74". */
export const numberRange = (first: number, count: number): string =>
	count > 1
		? m.ammo_number_range({ first: `#${first}`, last: `#${first + count - 1}` })
		: `#${first}`;

/**
 * The boxes to mark "älteste": of each product with more than one box with rounds left, the one bought first (then the
 * lowest number). Open boxes are booked before it (concept/data-model.md 4.4); they have their own mark.
 */
export function oldestBoxes(boxes: AmmoBox[]): Set<string> {
	const stock = new Map<string, AmmoBox[]>();
	for (const box of boxes) {
		if (box.rounds_remaining === 0) continue;
		stock.set(box.ammo_type_id, [...(stock.get(box.ammo_type_id) ?? []), box]);
	}
	const older = (a: AmmoBox, b: AmmoBox) =>
		a.purchase_date < b.purchase_date ||
		(a.purchase_date === b.purchase_date && a.box_no < b.box_no);
	return new Set(
		[...stock.values()]
			.filter((of) => of.length > 1)
			.map((of) => of.reduce((a, b) => (older(b, a) ? b : a)).id)
	);
}

/** The vendor of the box recorded last: the purchase form starts with it (concept/flows.md 2). */
export function lastVendor(boxes: AmmoBox[]): string {
	let last: AmmoBox | undefined;
	for (const box of boxes) {
		if (!last || Date.parse(box.created_at) > Date.parse(last.created_at)) last = box;
	}
	return last?.vendor_id ?? '';
}

export type PriceMode = 'box' | 'round' | 'total';

/** One product of the purchase form, as typed (the draft keeps it). */
export interface LineValues {
	type: string;
	boxes: string;
	rounds: string;
	mode: PriceMode;
	price: string;
	unknown: 'yes' | 'no';
	lot: string;
	article: string;
	url: string;
	note: string;
}

export const emptyLine = (): LineValues => ({
	type: '',
	boxes: '1',
	rounds: '',
	mode: 'box',
	price: '',
	unknown: 'no',
	lot: '',
	article: '',
	url: '',
	note: ''
});

/** A product picked: its rounds per box, price, article number and link; the count stays. */
export function withProduct(line: LineValues, type: AmmoType): LineValues {
	return {
		...line,
		type: type.id,
		rounds: type.default_rounds == null ? '' : String(type.default_rounds),
		mode: 'box',
		price: rappenText(type.default_price_rappen),
		unknown: 'no',
		article: type.article_no ?? '',
		url: type.url ?? ''
	};
}

/** The lines of a stored draft; a draft that does not read is one empty line. */
export function readLines(text: string): LineValues[] {
	try {
		const stored: unknown = JSON.parse(text);
		if (!Array.isArray(stored) || stored.length === 0) return [emptyLine()];
		return stored.slice(0, LINES_MAX).map((line) => ({ ...emptyLine(), ...line }));
	} catch {
		return [emptyLine()];
	}
}

/** A whole number typed, from `min` to `max`, or null. */
export function countOf(typed: string, min = 0, max = 1_000_000): number | null {
	const text = decimalText(typed);
	if (text === null || !/^\d{1,9}$/.test(text)) return null;
	const number = Number(text);
	return number >= min && number <= max ? number : null;
}

export interface PricePreview {
	/** The dearest and the cheapest box: a total does not always split evenly. */
	boxMin: number;
	boxMax: number;
	/** Thousandths of a franc, of the dearest box. */
	perRound: number;
	total: number;
}

/** What the typed price means for the other two forms; null while something is missing or no number. */
export function pricePreview(line: LineValues): PricePreview | null {
	const boxes = countOf(line.boxes, 1, BOXES_MAX);
	const rounds = countOf(line.rounds, 1);
	if (line.unknown === 'yes' || boxes === null || rounds === null) return null;
	try {
		let prices: number[];
		if (line.mode === 'round') {
			const millis = millisOf(line.price);
			if (millis === null) return null;
			prices = Array<number>(boxes).fill(boxPrice(millis, rounds));
		} else {
			const rappen = rappenOf(line.price);
			if (rappen === null) return null;
			prices =
				line.mode === 'box'
					? Array<number>(boxes).fill(rappen)
					: split(rappen, Array<number>(boxes).fill(1));
		}
		const boxMax = Math.max(...prices);
		return {
			boxMin: Math.min(...prices),
			boxMax,
			perRound: pricePerRound(boxMax, rounds),
			total: total(prices)
		};
	} catch {
		return null;
	}
}

/** Another form of the price: the typed one is converted, so the same money is meant. */
export function withMode(line: LineValues, mode: PriceMode): LineValues {
	if (mode === line.mode) return line;
	const preview = pricePreview(line);
	let price = line.price;
	if (preview) {
		if (mode === 'box') price = rappenText(preview.boxMax);
		else if (mode === 'round') price = millisText(preview.perRound);
		else price = rappenText(preview.total);
	}
	return { ...line, mode, price };
}

/**
 * The number the first box of each line gets: the product's next one, after the boxes of the lines above with the same
 * product. Null without a product.
 */
export function firstNumbers(lines: LineValues[], types: AmmoType[]): (number | null)[] {
	const taken = new Map<string, number>();
	return lines.map((line) => {
		const type = types.find((t) => t.id === line.type);
		if (!type) return null;
		const before = taken.get(type.id) ?? 0;
		taken.set(type.id, before + (countOf(line.boxes, 1, BOXES_MAX) ?? 0));
		return type.next_box_no + before;
	});
}

export interface Built<T> {
	input: T;
	/** Field name (as the server names it) to error code. */
	errors: Record<string, string>;
}

const text = (value: string) => (value.trim() === '' ? null : value.trim());

export function purchaseInput(
	values: { date: string; vendor_id: string; shipping: string; note: string },
	lines: LineValues[]
): Built<PurchaseInput> {
	const errors: Record<string, string> = {};
	let boxes = 0;
	const built = lines.map((line, index): PurchaseLine => {
		const at = (field: string) => `lines[${index}].${field}`;
		const count = countOf(line.boxes, 1, BOXES_MAX);
		const rounds = countOf(line.rounds, 1);
		if (!line.type) errors[at('ammo_type_id')] = 'required';
		if (count === null) errors[at('boxes')] = 'invalid';
		if (rounds === null) errors[at('rounds_per_box')] = 'invalid';
		boxes += count ?? 0;
		let price: LinePrice | null = null;
		if (line.unknown !== 'yes' && line.price.trim() !== '') {
			const amount = line.mode === 'round' ? millisOf(line.price) : rappenOf(line.price);
			if (amount === null) errors[at('price')] = 'invalid';
			else if (line.mode === 'box') price = { per_box: amount };
			else if (line.mode === 'round') price = { per_round: amount };
			else price = { total: amount };
		}
		return {
			ammo_type_id: line.type,
			boxes: count ?? 0,
			rounds_per_box: rounds ?? 0,
			price,
			lot_no: text(line.lot),
			article_no: text(line.article),
			url: text(line.url),
			note: text(line.note)
		};
	});
	if (boxes > BOXES_MAX) errors.lines = 'too_many_boxes';
	let shipping: number | null = null;
	if (values.shipping.trim() !== '') {
		shipping = rappenOf(values.shipping);
		if (shipping === null) errors.shipping_rappen = 'invalid';
	}
	return {
		input: {
			date: text(values.date),
			vendor_id: text(values.vendor_id),
			shipping_rappen: shipping,
			note: text(values.note),
			lines: built
		},
		errors
	};
}

export const reasonLabel = (reason: MovementReason): string =>
	({
		opening: m.ammo_reason_opening,
		adjustment: m.ammo_reason_adjustment,
		given: m.ammo_reason_given,
		defective: m.ammo_reason_defective,
		lost: m.ammo_reason_lost,
		session: m.ammo_reason_session
	})[reason]();

/** "20 von 50". */
export const remainingOf = (box: { rounds_remaining: number; rounds_initial: number }): string =>
	m.ammo_remaining_of({
		remaining: formatCount(box.rounds_remaining),
		initial: formatCount(box.rounds_initial)
	});

/** One box in a stock count: what was typed, and what the page showed then. */
export interface Counted {
	counted: string;
	before: number;
}

export function readCounts(stored: string): Record<string, Counted> {
	try {
		const parsed: unknown = JSON.parse(stored);
		return parsed !== null && typeof parsed === 'object' && !Array.isArray(parsed)
			? (parsed as Record<string, Counted>)
			: {};
	} catch {
		return {};
	}
}

/** The boxes of the count that differ, for the request; errors by box ID. */
export function countedBoxes(boxes: AmmoBox[], counts: Record<string, Counted>) {
	const counted: { box_id: string; rounds_before: number; counted: number }[] = [];
	const errors: Record<string, string> = {};
	for (const box of boxes) {
		const typed = counts[box.id];
		if (!typed) continue;
		const number = countOf(typed.counted, 0, MAX_COUNT);
		if (number === null) errors[box.id] = 'invalid';
		else if (number > box.rounds_initial) errors[box.id] = 'out_of_box';
		else if (number !== typed.before)
			counted.push({ box_id: box.id, rounds_before: typed.before, counted: number });
	}
	return { counted, errors };
}
