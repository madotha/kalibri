/*
 * The session form's logic without the page (concept/flows.md 3.1): what a line of the form is, the order of the two
 * pickers, the box preview (the same rules the server books by, `#lib/calc/allocation.ts`), the request and what
 * "Wie letztes Mal" copies.
 */
import type {
	AmmoBox,
	AmmoType,
	Item,
	LineInput,
	Lists,
	RangeSession,
	SessionInput,
	SessionSummary
} from '#lib/api/client.ts';
import { allocate, consumed, olderBox, type StockBox } from '#lib/calc/allocation.ts';
import { costOfRounds } from '#lib/calc/money.ts';
import { countOf } from '#lib/ammo/view.ts';

/** Most lines of one session (backend/crates/kalibri/src/api/range_sessions.rs). */
export const LINES_MAX = 200;
/** The option of a picker that means "typed as text, not from the app". */
export const FOREIGN = 'foreign';
export const SHOT_CHIPS = [10, 20, 25, 50];

/** One line as typed; the draft keeps it. */
export interface LineValues {
	/** Stable in the page, for the list of lines. */
	key: string;
	/** The saved line's ID when a session is edited; empty for a new line. */
	id: string;
	/** An item's ID, `FOREIGN`, or empty (no weapon). */
	weapon: string;
	foreignWeapon: string;
	/** A product's ID, `FOREIGN`, or empty (not picked yet). */
	ammo: string;
	foreignAmmo: string;
	foreignCalibre: string;
	shots: string;
	/** Rounds that did not fire or could not be used: they leave the stock but are no shots. */
	defective: string;
	/** Why they failed; empty: unknown. */
	cause: string;
	/**
	 * Rounds that leave the stock where they are not the shots and the defective ones: lost or broken bolts and
	 * arrows.
	 */
	lost: string;
	approximate: boolean;
	/** "Schachteln wählen": rounds typed per box ID; none: the app chooses. */
	chosen: Record<string, string>;
	/** The user accepted that the rounds the stock lacks stay unallocated. */
	keep: boolean;
	note: string;
	/** The weapon was taken over from the row above (desktop): alone it is not a line yet. */
	carried: boolean;
}

/** A version 4 UUID; `crypto.randomUUID` needs a secure context, and the app also runs over plain HTTP. */
export function newId(): string {
	const bytes = crypto.getRandomValues(new Uint8Array(16));
	bytes[6] = (bytes[6] & 0x0f) | 0x40;
	bytes[8] = (bytes[8] & 0x3f) | 0x80;
	const hex = [...bytes].map((b) => b.toString(16).padStart(2, '0')).join('');
	return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

export const emptyLine = (key: string = newId()): LineValues => ({
	key,
	id: '',
	weapon: '',
	foreignWeapon: '',
	ammo: '',
	foreignAmmo: '',
	foreignCalibre: '',
	shots: '',
	defective: '',
	cause: '',
	lost: '',
	approximate: false,
	chosen: {},
	keep: false,
	note: '',
	carried: false
});

/** The next row of the desktop's table: it starts with the weapon of the row above (concept/flows.md 3.2). */
export const nextLine = (above: LineValues): LineValues => ({
	...emptyLine(),
	weapon: above.weapon,
	foreignWeapon: above.foreignWeapon,
	carried: above.weapon !== ''
});

/** The lines of a stored draft; one that does not read is one empty line. */
export function readLines(text: string): LineValues[] {
	try {
		const stored: unknown = JSON.parse(text);
		if (!Array.isArray(stored) || stored.length === 0) return [emptyLine('first')];
		return stored.slice(0, LINES_MAX).map((line) => ({ ...emptyLine(), ...line }));
	} catch {
		return [emptyLine('first')];
	}
}

/** Nothing was typed or picked: left out when saving. */
export const isBlank = (line: LineValues): boolean =>
	(!line.weapon || line.carried) &&
	!line.ammo &&
	!line.shots.trim() &&
	!line.defective.trim() &&
	!line.cause.trim() &&
	!line.note.trim() &&
	!line.approximate;

/** A change of a line; other rounds or ammunition ask about a shortage again. */
export function changed(line: LineValues, part: Partial<LineValues>): LineValues {
	const next = { ...line, ...part };
	if ('weapon' in part || 'foreignWeapon' in part) next.carried = false;
	if (next.ammo !== line.ammo) {
		next.chosen = {};
		next.lost = '';
	}
	if (
		next.ammo !== line.ammo ||
		next.shots !== line.shots ||
		next.lost !== line.lost ||
		next.defective !== line.defective
	) {
		next.keep = false;
	}
	return next;
}

/** The lines of a saved session as the form shows them. */
export function sessionLines(session: RangeSession, types: AmmoType[]): LineValues[] {
	return session.lines.map((line) => {
		const reusable = types.find((t) => t.id === line.ammo_type_id)?.reusable ?? false;
		const usual = reusable ? line.defective : line.shots + line.defective;
		return {
			...emptyLine(line.id),
			id: line.id,
			weapon: line.item_id ?? (line.foreign_weapon ? FOREIGN : ''),
			foreignWeapon: line.foreign_weapon ?? '',
			ammo: line.ammo_type_id ?? FOREIGN,
			foreignAmmo: line.foreign_ammo ?? '',
			foreignCalibre: line.foreign_calibre_id ?? '',
			shots: String(line.shots),
			defective: line.defective > 0 ? String(line.defective) : '',
			cause: line.defect_cause ?? '',
			lost: line.consumed === usual ? '' : String(line.consumed),
			approximate: line.approximate,
			chosen: Object.fromEntries(
				(line.chosen_boxes ?? []).map((c) => [c.box_id, String(c.rounds)])
			),
			keep: line.unallocated > 0,
			note: line.note ?? ''
		};
	});
}

/** The IDs of the weapons or products by last use: `sessions` come newest first. */
export function lastUsed(sessions: SessionSummary[], of: 'item_ids' | 'ammo_type_ids'): string[] {
	return [...new Set(sessions.flatMap((s) => s[of]))];
}

/** The session "Wie letztes Mal" copies: the last one at this place and facility. */
export function lastThere(
	sessions: SessionSummary[],
	place: string,
	facility: string,
	except?: string
): SessionSummary | undefined {
	return sessions.find(
		(s) => s.id !== except && (s.place_id ?? '') === place && (s.facility_id ?? '') === facility
	);
}

/** Its lines with empty counts. A weapon that is gone is left out of its line. */
export function copyLines(session: RangeSession, items: Item[], types: AmmoType[]): LineValues[] {
	const lines = sessionLines(session, types).map((line) => ({
		...line,
		key: newId(),
		id: '',
		weapon: line.weapon === FOREIGN || items.some((i) => i.id === line.weapon) ? line.weapon : '',
		shots: '',
		defective: '',
		cause: '',
		lost: '',
		approximate: false,
		chosen: {},
		keep: false,
		note: ''
	}));
	return lines.length > 0 ? lines : [emptyLine()];
}

/** Ranks by last use; what was never used comes after, in the order of `name`. */
function byUse<T extends { id: string }>(recent: string[], name: (entry: T) => string) {
	const at = (id: string) => {
		const index = recent.indexOf(id);
		return index < 0 ? recent.length : index;
	};
	return (a: T, b: T) => at(a.id) - at(b.id) || name(a).localeCompare(name(b), 'de-CH');
}

/** Weapons as the picker offers them: last used first. */
export const sortWeapons = (
	items: Item[],
	recent: string[],
	name: (item: Item) => string
): Item[] => [...items].sort(byUse(recent, name));

/** The calibres of a weapon, and the ones its chambers also take (a 12/76 shoots 12/70). */
export function calibresOf(weapon: Item | undefined, lists: Lists) {
	const own = weapon?.calibre_ids ?? [];
	const accepted = lists.calibres.filter((c) => own.includes(c.id)).flatMap((c) => c.accepts);
	return { own, accepted: accepted.filter((id) => !own.includes(id)) };
}

/** How well a calibre fits a weapon: its own (0), one its chambers also take (1), any other (2). */
function fitOf(calibre: string, weapon: Item | undefined, lists: Lists): number {
	const { own, accepted } = calibresOf(weapon, lists);
	if (own.includes(calibre)) return 0;
	return accepted.includes(calibre) ? 1 : 2;
}

/**
 * Whether ammunition of this calibre (a product's, or the one named for foreign ammunition) fits the weapon; true when
 * there is nothing to compare: no calibre named, or the weapon names none. A hint only, never a block.
 */
export function fits(calibre: string, weapon: Item | undefined, lists: Lists): boolean {
	return !calibre || !weapon?.calibre_ids?.length || fitOf(calibre, weapon, lists) < 2;
}

/** Calibres as the picker of foreign ammunition offers them: those that fit first, the rest as they are listed. */
export function sortCalibres<T extends { id: string }>(
	calibres: T[],
	weapon: Item | undefined,
	lists: Lists
): T[] {
	return [...calibres].sort((a, b) => fitOf(a.id, weapon, lists) - fitOf(b.id, weapon, lists));
}

/**
 * Products as the picker offers them (concept/flows.md 3.1, step 3): in stock in the weapon's calibres (own, then
 * accepted), then the others in stock, then those without stock; in each group the last used first.
 */
export function sortProducts(
	types: AmmoType[],
	weapon: Item | undefined,
	lists: Lists,
	recent: string[],
	name: (type: AmmoType) => string
): AmmoType[] {
	const group = (type: AmmoType) => (type.rounds <= 0 ? 3 : fitOf(type.calibre_id, weapon, lists));
	const used = byUse(recent, name);
	return [...types].sort((a, b) => group(a) - group(b) || used(a, b));
}

/** The boxes as this session sees them: what they hold, plus what it took from them when it was saved. */
export function stockBoxes(boxes: AmmoBox[], saved: RangeSession | null): StockBox[] {
	// A session of the past (imported) books no stock: nothing to take boxes from.
	if (saved?.history) return [];
	const own = new Map<string, number>();
	for (const line of saved?.lines ?? []) {
		for (const taken of line.boxes) {
			own.set(taken.box_id, (own.get(taken.box_id) ?? 0) + taken.rounds);
		}
	}
	return boxes.map((box) => ({
		id: box.id,
		product: box.ammo_type_id,
		purchased: box.purchase_date,
		boxNo: box.box_no,
		size: box.rounds_initial,
		available: Math.min(box.rounds_initial, box.rounds_remaining + (own.get(box.id) ?? 0))
	}));
}

/** A count that may be left empty (then `empty`); undefined when it is no number. */
function optionalCount<T>(typed: string, empty: T): number | T | undefined {
	return typed.trim() === '' ? empty : (countOf(typed) ?? undefined);
}

/**
 * What a line takes out of the stock; null while the shots, the defective or the lost ones are no number, or the
 * lost ones are fewer than the defective ones.
 */
export function roundsOf(line: LineValues, types: AmmoType[]): number | null {
	const shots = countOf(line.shots);
	const defective = optionalCount(line.defective, 0);
	const lost = optionalCount(line.lost, null);
	if (shots === null || defective === undefined || lost === undefined) return null;
	const reusable = types.find((t) => t.id === line.ammo)?.reusable ?? false;
	try {
		return consumed(shots, defective, lost, reusable);
	} catch {
		return null;
	}
}

/** The boxes chosen with rounds, and their sum; entries that are no number make the sum null. */
export function chosenOf(line: LineValues): { chosen: [string, number][]; sum: number | null } {
	const chosen: [string, number][] = [];
	let sum: number | null = 0;
	for (const [box, typed] of Object.entries(line.chosen)) {
		if (typed.trim() === '') continue;
		const rounds = countOf(typed);
		if (rounds === null) sum = null;
		else if (rounds > 0) {
			chosen.push([box, rounds]);
			if (sum !== null) sum += rounds;
		}
	}
	return { chosen, sum };
}

export interface Take {
	box: StockBox;
	rounds: number;
	/** What the box held before this line took from it. */
	held: number;
}

export interface LinePreview {
	takes: Take[];
	unallocated: number;
	/** Cost of the rounds from boxes with a price. */
	cost: number;
	withoutPrice: boolean;
}

/**
 * Which boxes each line takes its rounds from, as the server will book them; null for a line without a product from
 * the stock or without a number.
 */
export function preview(
	lines: LineValues[],
	types: AmmoType[],
	boxes: AmmoBox[],
	saved: RangeSession | null
): (LinePreview | null)[] {
	if (saved?.history) return lines.map(() => null);
	const stock = stockBoxes(boxes, saved);
	const demands = lines.map((line) => {
		if (!line.ammo || line.ammo === FOREIGN) return null;
		const rounds = roundsOf(line, types);
		if (rounds === null) return null;
		const { chosen, sum } = chosenOf(line);
		return {
			product: line.ammo,
			rounds,
			chosen: chosen.length > 0 && sum === rounds ? chosen : undefined,
			previous: saved?.lines.find((l) => l.id === line.id)?.boxes.map((b) => b.box_id)
		};
	});
	const allocations = allocate(
		stock,
		demands.filter((d) => d !== null)
	);
	let next = 0;
	const byLine = demands.map((demand) => (demand === null ? null : allocations[next++]));
	// The order of the booking: chosen lines first, then the others.
	const order = byLine
		.map((_, index) => index)
		.sort((a, b) => Number(!demands[a]?.chosen) - Number(!demands[b]?.chosen));
	const left = new Map(stock.map((box) => [box.id, box.available]));
	const result: (LinePreview | null)[] = lines.map(() => null);
	for (const index of order) {
		const allocation = byLine[index];
		if (!allocation) continue;
		let cost = 0;
		let withoutPrice = false;
		const takes = allocation.takes.map(([id, rounds]) => {
			const box = stock.find((b) => b.id === id) as StockBox;
			const held = left.get(id) ?? 0;
			left.set(id, held - rounds);
			const price = boxes.find((b) => b.id === id)?.price_rappen;
			if (price == null) withoutPrice = true;
			else cost += costOfRounds(price, box.size, box.size - held, rounds);
			return { box, rounds, held };
		});
		result[index] = { takes, unallocated: allocation.unallocated, cost, withoutPrice };
	}
	return result;
}

/** For the hint "#61 ist älter" under a chosen box: the number of an older box that was not chosen. */
export function olderThan(stock: StockBox[], line: LineValues, boxId: string): number | null {
	const chosen = chosenOf(line).chosen.map(([id]) => id);
	if (!chosen.includes(boxId)) return null;
	const older = olderBox(stock, chosen, boxId);
	return stock.find((b) => b.id === older)?.boxNo ?? null;
}

export interface SessionValues extends Record<string, string> {
	version: string;
	date: string;
	place: string;
	facility: string;
	note: string;
	/** The lines as JSON. */
	lines: string;
	/** Made with the first save of this draft, so that a retry never saves twice. */
	client_id: string;
}

export interface Built {
	input: SessionInput;
	/** Field (`lines[i].shots`, i the line in the form) to error code. */
	errors: Record<string, string>;
	/** The form's line of each line of the request. */
	index: number[];
}

const text = (value: string) => (value.trim() === '' ? null : value.trim());

export function sessionInput(values: SessionValues, types: AmmoType[]): Built {
	const errors: Record<string, string> = {};
	const index: number[] = [];
	const lines: LineInput[] = [];
	readLines(values.lines).forEach((line, i) => {
		if (isBlank(line)) return;
		const at = (field: string) => `lines[${i}].${field}`;
		const shots = countOf(line.shots);
		const lost = line.lost.trim() === '' ? null : countOf(line.lost);
		const defective = optionalCount(line.defective, 0);
		const cause = text(line.cause);
		const rounds = roundsOf(line, types);
		if (shots === null) errors[at('shots')] = line.shots.trim() === '' ? 'required' : 'invalid';
		if (line.lost.trim() !== '' && lost === null) errors[at('consumed')] = 'invalid';
		if (defective === undefined) errors[at('defective')] = 'invalid';
		else if (lost !== null && lost < defective) errors[at('defective')] = 'too_large';
		else if (cause !== null && defective === 0) errors[at('defective')] = 'required';
		if (!line.ammo || (line.ammo === FOREIGN && !line.foreignAmmo.trim())) {
			errors[at(line.ammo ? 'foreign_ammo' : 'ammo_type_id')] = 'required';
		}
		if (line.weapon === FOREIGN && !line.foreignWeapon.trim()) {
			errors[at('foreign_weapon')] = 'required';
		}
		const foreign = line.ammo === FOREIGN;
		const { chosen, sum } = chosenOf(line);
		const choosing = !foreign && (chosen.length > 0 || sum === null);
		if (choosing && rounds !== null && sum !== rounds) errors[at('boxes')] = 'sum';
		index.push(i);
		lines.push({
			id: line.id || null,
			item_id: line.weapon && line.weapon !== FOREIGN ? line.weapon : null,
			foreign_weapon: line.weapon === FOREIGN ? text(line.foreignWeapon) : null,
			ammo_type_id: foreign ? null : line.ammo || null,
			foreign_ammo: foreign ? text(line.foreignAmmo) : null,
			foreign_calibre_id: foreign ? text(line.foreignCalibre) : null,
			shots: shots ?? 0,
			defective: defective ?? 0,
			defect_cause: cause,
			consumed: lost,
			approximate: line.approximate,
			boxes: choosing ? chosen.map(([box_id, n]) => ({ box_id, rounds: n })) : null,
			note: text(line.note)
		});
	});
	if (lines.length === 0) errors.lines = 'required';
	if (!values.date) errors.date = 'required';
	return {
		input: {
			date: text(values.date),
			place_id: text(values.place),
			facility_id: text(values.facility),
			note: text(values.note),
			lines
		},
		errors,
		index
	};
}

/**
 * Whether the saved session is what was sent. A `POST` whose answer got lost may have saved an earlier state of the
 * draft: the server then answers with that one.
 */
export function isSaved(session: RangeSession, input: SessionInput): boolean {
	const line = (l: LineInput) => [
		l.item_id ?? null,
		l.foreign_weapon ?? null,
		l.ammo_type_id ?? null,
		l.foreign_ammo ?? null,
		l.foreign_calibre_id ?? null,
		l.shots,
		l.defective ?? 0,
		l.defect_cause ?? null,
		l.approximate ?? false,
		l.note ?? null,
		(l.boxes ?? []).map((b) => `${b.box_id}:${b.rounds}`).join()
	];
	const sent = [
		input.date,
		input.place_id ?? null,
		input.note ?? null,
		input.lines.map((l) => [...line(l), l.consumed ?? null])
	];
	const stored = [
		session.date,
		session.place_id ?? null,
		session.note ?? null,
		session.lines.map((l, i) => [
			...line({ ...l, boxes: l.chosen_boxes }),
			input.lines[i]?.consumed == null ? null : l.consumed
		])
	];
	return JSON.stringify(sent) === JSON.stringify(stored);
}

export type Fix = 'lower' | 'keep' | 'foreign';

/**
 * What to do with a line that wants more than the stock holds (concept/flows.md 3.3): lower the count to what is
 * there, keep the rest as unallocated, or book the rest as foreign ammunition in a line of its own.
 */
export function fixShortage(
	lines: LineValues[],
	at: number,
	fix: Fix,
	unallocated: number,
	types: AmmoType[],
	name: string
): LineValues[] {
	const line = lines[at];
	const rounds = roundsOf(line, types) ?? 0;
	const there = rounds - unallocated;
	const type = types.find((t) => t.id === line.ammo);
	// The defective rounds come first out of what is there; they are at most that many.
	const defective = Math.min(countOf(line.defective) ?? 0, there);
	const kept = {
		defective: defective > 0 ? String(defective) : '',
		cause: defective > 0 ? line.cause : ''
	};
	// Bolts and arrows: the shortage is about the lost ones, the shots stay.
	const lowered: LineValues = type?.reusable
		? { ...line, ...kept, lost: String(there), chosen: {} }
		: { ...line, ...kept, shots: String(there - defective), lost: '', chosen: {} };
	if (fix === 'keep') return lines.map((l, i) => (i === at ? { ...l, keep: true } : l));
	if (fix === 'lower') return lines.map((l, i) => (i === at ? lowered : l));
	const foreign: LineValues = {
		...emptyLine(),
		weapon: line.weapon,
		foreignWeapon: line.foreignWeapon,
		ammo: FOREIGN,
		foreignAmmo: name,
		foreignCalibre: type?.calibre_id ?? '',
		shots: String(unallocated),
		approximate: line.approximate
	};
	if (rounds === unallocated) {
		// Nothing of the product is there: the line itself becomes the foreign one.
		return lines.map((l, i) =>
			i === at
				? {
						...foreign,
						key: l.key,
						id: l.id,
						shots: l.shots,
						defective: l.defective,
						cause: l.cause,
						note: l.note
					}
				: l
		);
	}
	return lines.flatMap((l, i) => (i === at ? [lowered, foreign] : [l]));
}
