/*
 * The capture of an event's shots (concept/flows.md 4, step 3): the matrix of the old sheet, one row per weapon and
 * ammunition (and box, when one is chosen), one cell per participant. Every cell with something in it is one line of
 * the session, so the lines are checked, previewed and booked like those of every session (`#lib/sessions/form.ts`).
 */
import type { AmmoType, LineInput, RangeSession, SessionLine } from '#lib/api/client.ts';
import { countOf } from '#lib/ammo/view.ts';
import { rappenOf, rappenText } from '#lib/number.ts';
import {
	emptyLine,
	FOREIGN,
	LINES_MAX,
	newId,
	roundsOf,
	sessionInput,
	sessionLines,
	type LineValues,
	type SessionValues
} from '#lib/sessions/form.ts';

/** One participant's part of a row, as typed, with what the page does not show of a saved line. */
export interface Cell {
	id: string;
	shots: string;
	defective: string;
	cause: string;
	lost: string;
	/** Foreign ammunition: what it cost this participant. */
	price: string;
	approximate: boolean;
	note: string;
	/** Boxes chosen for a saved line, when the row has not one box for all. */
	chosen: Record<string, string>;
}

/** `box`: one box for the whole row (its ID), `KEPT` for saved choices that differ, or empty (the app chooses). */
export const KEPT = 'kept';

export interface ShotRow {
	key: string;
	weapon: string;
	foreignWeapon: string;
	ammo: string;
	foreignAmmo: string;
	foreignCalibre: string;
	box: string;
	/** By the participant's ID. */
	cells: Record<string, Cell>;
}

export const emptyCell = (): Cell => ({
	id: '',
	shots: '',
	defective: '',
	cause: '',
	lost: '',
	price: '',
	approximate: false,
	note: '',
	chosen: {}
});

export const emptyRow = (key: string = newId()): ShotRow => ({
	key,
	weapon: '',
	foreignWeapon: '',
	ammo: '',
	foreignAmmo: '',
	foreignCalibre: '',
	box: '',
	cells: {}
});

/** The next row starts with the weapon of the row above (flows 3.2). */
export const nextRow = (above: ShotRow): ShotRow => ({
	...emptyRow(),
	weapon: above.weapon,
	foreignWeapon: above.foreignWeapon
});

export function readRows(text: string): ShotRow[] {
	try {
		const stored: unknown = JSON.parse(text);
		if (!Array.isArray(stored) || stored.length === 0) return [emptyRow('first')];
		return stored.map((row) => ({ ...emptyRow(), ...row }));
	} catch {
		return [emptyRow('first')];
	}
}

export const cellOf = (row: ShotRow, participant: string): Cell =>
	row.cells[participant] ?? emptyCell();

/** Something was typed into the cell: it is a line of the session. */
export const isFilled = (cell: Cell): boolean =>
	cell.lost.trim() !== '' ||
	(cell.shots.trim() !== '' && cell.shots.trim() !== '0') ||
	(cell.defective.trim() !== '' && cell.defective.trim() !== '0');

/** The one box a saved line chose, `KEPT` for several, or none. */
function boxOf(line: SessionLine): string {
	const chosen = line.chosen_boxes ?? [];
	return chosen.length === 0 ? '' : chosen.length === 1 ? chosen[0].box_id : KEPT;
}

/**
 * The rows of a saved session: lines of the same weapon, ammunition and box share a row, one per participant; a
 * second line of one participant gets a row of its own, so none is lost.
 */
export function sessionRows(session: RangeSession, types: AmmoType[]): ShotRow[] {
	const rows: (ShotRow & { group: string })[] = [];
	const shown = sessionLines(session, types);
	session.lines.forEach((line, i) => {
		const value = shown[i];
		const participant = line.participant_id ?? '';
		const box = boxOf(line);
		const head = {
			weapon: value.weapon,
			foreignWeapon: value.foreignWeapon,
			ammo: value.ammo,
			foreignAmmo: value.foreignAmmo,
			foreignCalibre: value.foreignCalibre,
			box
		};
		const group = JSON.stringify(head);
		let row = rows.find((r) => r.group === group && !(participant in r.cells));
		if (!row) rows.push((row = { ...emptyRow(line.id), ...head, group, cells: {} }));
		row.cells[participant] = {
			id: line.id,
			shots: value.shots,
			defective: value.defective,
			cause: value.cause,
			lost: value.lost,
			price: line.foreign_price_rappen ? rappenText(line.foreign_price_rappen) : '',
			approximate: value.approximate,
			note: value.note,
			chosen: box === KEPT ? value.chosen : {}
		};
	});
	return rows.length === 0
		? [emptyRow('first')]
		: rows.map(({ group, ...row }) => (void group, row));
}

export interface Expanded {
	/** The cells as lines of the session form. */
	lines: LineValues[];
	/** Where each line stands: the row and the participant. */
	at: { row: number; participant: string }[];
}

/** The lines of the matrix, row by row in the order of the participants. */
export function expand(
	rows: ShotRow[],
	participants: readonly string[],
	types: AmmoType[]
): Expanded {
	const lines: LineValues[] = [];
	const at: Expanded['at'] = [];
	rows.forEach((row, index) => {
		for (const participant of participants) {
			const cell = cellOf(row, participant);
			if (!isFilled(cell)) continue;
			const line: LineValues = {
				...emptyLine(`${row.key}/${participant}`),
				id: cell.id,
				weapon: row.weapon,
				foreignWeapon: row.foreignWeapon,
				ammo: row.ammo,
				foreignAmmo: row.foreignAmmo,
				foreignCalibre: row.foreignCalibre,
				shots: cell.shots.trim() === '' ? '0' : cell.shots,
				defective: cell.defective,
				cause: countOf(cell.defective) ? cell.cause : '',
				lost: cell.lost,
				approximate: cell.approximate,
				note: cell.note
			};
			const rounds = roundsOf(line, types);
			if (row.box === KEPT) {
				// The saved choice, while it still adds up to the line.
				const sum = Object.values(cell.chosen).reduce((all, n) => all + Number(n), 0);
				if (sum === rounds) line.chosen = cell.chosen;
			} else if (row.box && row.ammo !== FOREIGN && rounds) {
				line.chosen = { [row.box]: String(rounds) };
			}
			lines.push(line);
			at.push({ row: index, participant });
		}
	});
	return { lines, at };
}

export interface ShotsBuilt {
	lines: LineInput[];
	/** `rows[r].field` or `rows[r].cells.<participant>.field` to error code. */
	errors: Record<string, string>;
	/** Where the line at each place of the request stands. */
	at: Expanded['at'];
}

const ROW_FIELDS = [
	'ammo_type_id',
	'item_id',
	'foreign_ammo',
	'foreign_weapon',
	'foreign_calibre_id'
];

/** The field of the form for a field of a line of the request or of the expansion. */
export function fieldAt(where: Expanded['at'][number], field: string): string {
	return ROW_FIELDS.includes(field)
		? `rows[${where.row}].${field}`
		: `rows[${where.row}].cells.${where.participant}.${field}`;
}

/** The lines of the request, with their participants; checked like every session's. */
export function shotsInput(
	rows: ShotRow[],
	participants: readonly string[],
	types: AmmoType[],
	values: SessionValues
): ShotsBuilt {
	const { lines, at } = expand(rows, participants, types);
	const built = sessionInput({ ...values, lines: JSON.stringify(lines) }, types);
	const errors: Record<string, string> = {};
	for (const [field, code] of Object.entries(built.errors)) {
		const match = /^lines\[(\d+)\]\.(.*)$/.exec(field);
		if (match) errors[fieldAt(at[Number(match[1])], match[2])] = code;
		else errors[field] = code;
	}
	if (lines.length === 0) errors.lines = 'required';
	if (lines.length > LINES_MAX) errors.lines = 'too_long';
	const sent = built.input.lines.map((line, i) => {
		const where = at[built.index[i]];
		const cell = cellOf(rows[where.row], where.participant);
		const foreign = rows[where.row].ammo === FOREIGN;
		const price = foreign && cell.price.trim() !== '' ? rappenOf(cell.price) : null;
		if (foreign && cell.price.trim() !== '' && price === null)
			errors[fieldAt(where, 'foreign_price_rappen')] = 'invalid';
		return {
			...line,
			participant_id: where.participant,
			// 0 takes a price away again; left out, the server would keep it.
			foreign_price_rappen: foreign ? (price ?? 0) : null
		};
	});
	return { lines: sent, errors, at: built.index.map((i) => at[i]) };
}
