/*
 * The event page's logic without the page (concept/flows.md 4): what the form holds, the request made from it, the
 * live preview of the settlement while it is edited (`#lib/calc/settlement.ts`, the same rules as the server; after
 * a save the server's numbers are shown), the table of the result and the text to copy.
 */
import type { CostSection, CostSplit, Event, EventInput, SettlementView } from '#lib/api/client.ts';
import { settle, type CostLine, type Settlement, type ShotLine } from '#lib/calc/settlement.ts';
import { formatDate, formatMoney, millisOf, rappenOf, rappenText } from '#lib/number.ts';

/** A column of the event. */
export interface Person {
	/** The participant's ID, or one made by the page for a new one. */
	key: string;
	/** Empty for a participant that is not saved yet. */
	id: string;
	/** Empty for the user. */
	name: string;
	self: boolean;
}

/** A cost line as typed. */
export interface CostValues {
	key: string;
	id: string;
	section: CostSection;
	description: string;
	quantity: string;
	price: string;
	split: CostSplit;
	/** `equal`: the keys of those who are not ticked. */
	excluded: string[];
	/** `direct`: the amount per participant's key. */
	amounts: Record<string, string>;
}

export interface EventValues extends Record<string, string> {
	version: string;
	name: string;
	date: string;
	place: string;
	facility: string;
	note: string;
	/** "Mich einbeziehen": `1` or empty. */
	include: string;
	/** `Person[]` as JSON. */
	people: string;
	/** Amount per weapon (item ID) as JSON. */
	rates: string;
	/** `CostValues[]` as JSON. */
	costs: string;
	/** Price per box ID typed for this event, as JSON. */
	prices: string;
}

/** A stored JSON field of the draft; `empty` when it does not read. */
export function read<T>(text: string, empty: T): T {
	try {
		const value: unknown = JSON.parse(text);
		return value !== null && typeof value === 'object' ? (value as T) : empty;
	} catch {
		return empty;
	}
}

/** Thousandths as typed: 1500 is "1.5", 1000 is "1". */
export function quantityText(milli: number): string {
	const digits = String(milli).padStart(4, '0');
	return `${digits.slice(0, -3)}.${digits.slice(-3)}`.replace(/\.?0+$/, '');
}

export function eventValues(event: Event): EventValues {
	const people: Person[] = event.participants.map((p) => ({
		key: p.id,
		id: p.id,
		name: p.name ?? '',
		self: p.is_self
	}));
	const costs: CostValues[] = event.cost_lines.map((line) => ({
		key: line.id,
		id: line.id,
		section: line.section,
		description: line.description,
		quantity: line.split === 'direct' ? '' : quantityText(line.quantity_milli),
		price: line.split === 'direct' ? '' : rappenText(line.unit_price_rappen),
		split: line.split,
		excluded:
			line.split === 'equal' ? people.filter((_, i) => !line.included[i]).map((p) => p.key) : [],
		amounts:
			line.split === 'direct'
				? Object.fromEntries(people.map((p, i) => [p.key, rappenText(line.amounts[i])]))
				: {}
	}));
	return {
		version: String(event.version),
		name: event.name,
		date: event.date,
		place: event.place_id ?? '',
		facility: event.facility_id ?? '',
		note: event.note ?? '',
		include: event.prep_include_self ? '1' : '',
		people: JSON.stringify(people),
		rates: JSON.stringify(
			Object.fromEntries(event.prep_rates.map((r) => [r.item_id, rappenText(r.rate_rappen)]))
		),
		costs: JSON.stringify(costs),
		prices: JSON.stringify(
			Object.fromEntries(event.box_prices.map((p) => [p.box_id, rappenText(p.price_rappen)]))
		)
	};
}

/** An amount that may be left empty (0); null when it is none. */
const money = (typed: string): number | null => (typed.trim() === '' ? 0 : rappenOf(typed));
const QUANTITY_MAX = 999_999_999;
const quantity = (typed: string): number | null => {
	if (typed.trim() === '') return null;
	const milli = millisOf(typed);
	return milli !== null && milli <= QUANTITY_MAX ? milli : null;
};

export interface Built {
	input: EventInput;
	/** Field as the server names it (`cost_lines[0].description`) to error code. */
	errors: Record<string, string>;
}

/** The request of the form; `weapons` are the items that have a preparation row. */
export function eventInput(values: EventValues, weapons: readonly string[]): Built {
	const errors: Record<string, string> = {};
	const people = read<Person[]>(values.people, []);
	const rates = read<Record<string, string>>(values.rates, {});
	const prices = read<Record<string, string>>(values.prices, {});
	if (!values.name.trim()) errors.name = 'required';
	if (!values.date) errors.date = 'required';
	const amountOf = (typed: string, field: string) => {
		const rappen = money(typed);
		if (rappen === null) errors[field] = 'invalid';
		return rappen ?? 0;
	};
	const costLines = read<CostValues[]>(values.costs, []).map((line, i) => {
		const at = (field: string) => `cost_lines[${i}].${field}`;
		if (!line.description.trim()) errors[at('description')] = 'required';
		const direct = line.split === 'direct';
		const milli = direct ? 0 : quantity(line.quantity);
		if (milli === null)
			errors[at('quantity_milli')] = line.quantity.trim() ? 'invalid' : 'required';
		return {
			id: line.id || null,
			section: line.section,
			description: line.description.trim(),
			quantity_milli: milli ?? 0,
			unit_price_rappen: direct ? 0 : amountOf(line.price, at('unit_price_rappen')),
			split: line.split,
			included: line.split === 'equal' ? people.map((p) => !line.excluded.includes(p.key)) : null,
			amounts: direct
				? people.map((p, at_) => amountOf(line.amounts[p.key] ?? '', at(`amounts[${at_}]`)))
				: null
		};
	});
	return {
		input: {
			name: values.name.trim(),
			date: values.date || null,
			place_id: values.place || null,
			facility_id: values.facility || null,
			note: values.note.trim() || null,
			prep_include_self: values.include === '1',
			participants: people.map((p) => ({
				id: p.id || null,
				name: p.self ? null : p.name,
				is_self: p.self
			})),
			prep_rates: weapons
				.filter((id) => id in rates)
				.map((id) => ({ item_id: id, rate_rappen: amountOf(rates[id], `prep_rates.${id}`) })),
			cost_lines: costLines,
			box_prices: Object.entries(prices)
				.filter(([, typed]) => typed.trim() !== '')
				.map(([box_id, typed]) => ({
					box_id,
					price_rappen: amountOf(typed, `box_prices.${box_id}`)
				})),
			version: Number(values.version)
		},
		errors
	};
}

/**
 * The settlement as it would be with what is typed, from the shots and rounds the server counted (a session is saved
 * before it shows here). Numbers that do not read count as nothing; null when it cannot be calculated.
 */
export function previewSettlement(view: SettlementView, values: EventValues): Settlement | null {
	const people = read<Person[]>(values.people, []);
	const self = people.findIndex((p) => p.self);
	// A column of the saved settlement to its place now.
	const place = view.participant_ids.map((id) => people.findIndex((p) => p.id === id));
	const rates = read<Record<string, string>>(values.rates, {});
	const prices = read<Record<string, string>>(values.prices, {});
	const lines: ShotLine[] = [];
	view.participant_ids.forEach((_, old) => {
		const takes: [number, number][] = [];
		view.boxes.forEach((box, at) => {
			if (box.rounds[old] > 0) takes.push([at, box.rounds[old]]);
		});
		if (place[old] >= 0 && (takes.length > 0 || view.shots[old] > 0))
			lines.push({ participant: place[old], shots: view.shots[old], takes });
	});
	for (const foreign of view.foreign) {
		const old = foreign.line.shares.findIndex((s) => s !== 0);
		lines.push({
			participant: old < 0 || place[old] < 0 ? self : place[old],
			shots: 0,
			foreign: true,
			price: foreign.line.total_rappen
		});
	}
	const costLines = read<CostValues[]>(values.costs, []).map((line): CostLine => {
		if (line.split === 'direct') {
			return {
				section: line.section,
				split: 'direct',
				amounts: people.map((p) => money(line.amounts[p.key] ?? '') ?? 0)
			};
		}
		const base = {
			section: line.section,
			quantity: quantity(line.quantity) ?? 0,
			unitPrice: money(line.price) ?? 0
		};
		return line.split === 'equal'
			? { ...base, split: 'equal', included: people.map((p) => !line.excluded.includes(p.key)) }
			: { ...base, split: 'by_shots' };
	});
	try {
		return settle({
			participants: people.length,
			self,
			includeSelf: values.include === '1',
			boxes: view.boxes.map((box) => {
				const typed = prices[box.box_id]?.trim();
				const price = typed ? rappenOf(typed) : box.price_typed ? null : (box.price_rappen ?? null);
				return { price, size: box.rounds_initial };
			}),
			lines,
			prepRates: view.preparation_rates.map((r) => money(rates[r.item_id] ?? '') ?? 0),
			costLines
		});
	} catch {
		return null;
	}
}

export interface Row {
	key: string;
	label: string;
	total: number;
	shares: number[];
	error: boolean;
}

export type SectionKind = 'ammunition' | 'preparation' | 'services' | 'other';

export interface Section {
	kind: SectionKind;
	rows: Row[];
	subtotal: { total: number; shares: number[] };
}

export interface Table {
	shots: number[];
	/** Only sections with lines. */
	sections: Section[];
	total: { total: number; shares: number[] };
	checksum: number;
}

export interface Labels {
	box: (box: SettlementView['boxes'][number]) => string;
	foreign: (name: string) => string;
	preparation: string;
}

/**
 * The result as a table: the saved settlement, or its preview with what is typed (`preview`, with the cost lines of
 * the form). Boxes the event took nothing from are left out.
 */
export function resultTable(
	view: SettlementView,
	labels: Labels,
	preview: Settlement | null = null,
	values: EventValues | null = null
): Table {
	const row = (
		key: string,
		label: string,
		line: { total?: number; total_rappen?: number; shares: number[]; error?: string | null }
	): Row => ({
		key,
		label,
		total: line.total_rappen ?? line.total ?? 0,
		shares: line.shares,
		error: line.error != null
	});
	const used = view.boxes
		.map((box, at) => ({ box, at }))
		.filter(({ box }) => box.rounds.some((r) => r > 0));
	const ammunition = [
		...used.map(({ box, at }) =>
			row(box.box_id, labels.box(box), preview ? preview.boxes[at] : box.line)
		),
		...view.foreign.map((f, at) =>
			row(f.line_id, labels.foreign(f.foreign_ammo), preview ? preview.foreign[at] : f.line)
		)
	];
	const prepared = preview ? preview.preparation : view.preparation;
	const preparation = prepared ? [row('preparation', labels.preparation, prepared)] : [];
	const typed = preview && values ? read<CostValues[]>(values.costs, []) : null;
	const costs = typed
		? typed.map((c, i) => ({
				section: c.section,
				row: row(c.key, c.description, preview!.costLines[i])
			}))
		: view.cost_lines.map((c) => ({
				section: c.section,
				row: row(c.cost_line_id, c.description, c.line)
			}));
	const sums = preview
		? {
				ammunition: preview.subtotals.ammunition,
				preparation: preview.subtotals.preparation,
				services: preview.subtotals.services,
				other: preview.subtotals.other
			}
		: view.subtotals;
	const sum = (s: { total?: number; total_rappen?: number; shares: number[] }) => ({
		total: s.total_rappen ?? s.total ?? 0,
		shares: s.shares
	});
	const sections: Section[] = [
		{ kind: 'ammunition', rows: ammunition, subtotal: sum(sums.ammunition) },
		{ kind: 'preparation', rows: preparation, subtotal: sum(sums.preparation) },
		{
			kind: 'services',
			rows: costs.filter((c) => c.section === 'service').map((c) => c.row),
			subtotal: sum(sums.services)
		},
		{
			kind: 'other',
			rows: costs.filter((c) => c.section === 'other').map((c) => c.row),
			subtotal: sum(sums.other)
		}
	];
	return {
		shots: preview ? preview.shots : view.shots,
		sections: sections.filter((s) => s.rows.length > 0),
		total: sum(preview ? preview.total : view.total),
		checksum: preview ? preview.checksum : view.checksum
	};
}

export interface CopyLabels {
	shots: (name: string, count: number) => string;
	ammunition: string;
	preparation: string;
	total: string;
}

/**
 * The statement for a chat (flows 4): the event, the person's shots, the ammunition, each rent and other line, the
 * preparation and the total, the amounts in one column. Lines that are nothing for this person are left out.
 */
export function copyText(
	head: { title: string; date: string; where: string },
	name: string,
	column: number,
	view: SettlementView,
	labels: CopyLabels
): string {
	const costs = (section: CostSection): [string, number][] =>
		view.cost_lines
			.filter((c) => c.section === section)
			.map((c) => [c.description, c.line.shares[column]]);
	const lines: [string, number][] = [
		[labels.ammunition, view.subtotals.ammunition.shares[column]],
		...costs('service'),
		[labels.preparation, view.subtotals.preparation.shares[column]],
		...costs('other')
	];
	const shown = lines.filter(([, amount]) => amount !== 0);
	shown.push([labels.total, view.total.shares[column]]);
	const amounts = shown.map(([, amount]) => formatMoney(amount).replace(/^CHF\s/, ''));
	const label = Math.max(...shown.map(([text]) => text.length));
	const width = Math.max(...amounts.map((a) => a.length));
	return [
		[[head.title, formatDate(head.date)].join(' '), head.where].filter(Boolean).join(', '),
		labels.shots(name, view.shots[column]),
		...shown.map(([text], i) => `${text.padEnd(label)}  CHF ${amounts[i].padStart(width)}`)
	].join('\n');
}
