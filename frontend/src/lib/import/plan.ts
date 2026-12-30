/**
 * What the wizard keeps in the browser (concept/flows.md 6): per sheet its kind, header row, columns and rows left
 * out, the choices for list values and single boxes; and how they become the plan that preview and commit take.
 * Pure functions, no Svelte.
 */
import type {
	AmmoChoice,
	AmmoPreview,
	BoxChoice,
	ImportField,
	ImportList,
	ImportPreview,
	ListChoice,
	ListValue,
	PlanRequest,
	SheetInfo,
	SheetKind,
	UploadInfo,
	WeaponChoice,
	WeaponPreview
} from '../api/client.ts';

/** The fields of each kind of sheet, in the order they are offered (backend/crates/kalibri/src/import). */
export const FIELDS: Record<SheetKind, readonly ImportField[]> = {
	items: [
		'category',
		'subcategory',
		'manufacturer',
		'model',
		'calibre',
		'serial_number',
		'description',
		'remark',
		'label',
		'quantity',
		'list_price',
		'paid_price',
		'purchase_date',
		'vendor',
		'url',
		'article_no'
	],
	ammo: [
		'category',
		'calibre',
		'manufacturer',
		'description',
		'box_no',
		'rounds',
		'rounds_used',
		'rounds_remaining',
		'paid_price',
		'price_per_round',
		'purchase_date',
		'vendor',
		'article_no',
		'url',
		'lot_no',
		'remark'
	],
	sessions: [
		'date',
		'manufacturer',
		'model',
		'serial_number',
		'label',
		'calibre',
		'ammo_brand',
		'description',
		'shots',
		'defective',
		'defect_cause',
		'approximate',
		'place',
		'facility',
		'remark',
		'session_note'
	]
};

/** The fields a column must be chosen for. */
export const REQUIRED: Record<SheetKind, readonly ImportField[]> = {
	items: ['category', 'model'],
	ammo: ['category', 'calibre', 'manufacturer', 'description', 'rounds', 'purchase_date'],
	sessions: ['date', 'shots']
};

export interface SheetState {
	sheet: number;
	name: string;
	kind: SheetKind | 'skip';
	/** As typed; from 1 as in the spreadsheet program. */
	headerRow: string;
	/** By column, from 0; empty: the column is skipped. */
	columns: (ImportField | '')[];
	excluded: number[];
	again: number[];
}

/** The row typed as the header row, or null when it is none of the sheet. */
export function headerRowOf(state: SheetState, info: SheetInfo): number | null {
	const text = state.headerRow.trim();
	if (!/^\d{1,6}$/.test(text)) return null;
	const row = Number(text);
	return row >= 1 && row <= info.rows ? row : null;
}

/**
 * The proposals of the server for a sheet as a kind: they are made for the detected header row, so another row starts
 * with every column skipped.
 */
export function proposedColumns(
	info: SheetInfo,
	kind: SheetKind | 'skip',
	headerRow: number | null
): (ImportField | '')[] {
	const columns: (ImportField | '')[] = Array.from({ length: info.columns }, () => '');
	if (kind === 'skip' || headerRow !== info.header_row) return columns;
	for (const header of info.headers) {
		if (header.field && FIELDS[kind].includes(header.field) && header.column < columns.length) {
			columns[header.column] = header.field;
		}
	}
	return columns;
}

export function initialSheets(info: UploadInfo): SheetState[] {
	return info.sheets.map((sheet) => {
		const kind = sheet.kind ?? 'skip';
		return {
			sheet: sheet.sheet,
			name: sheet.name,
			kind,
			headerRow: String(sheet.header_row ?? 1),
			columns: proposedColumns(sheet, kind, sheet.header_row ?? null),
			excluded: [],
			again: []
		};
	});
}

/** The required fields without a column, and the fields chosen for more than one (the remark may be). */
export function columnProblems(state: SheetState): {
	missing: ImportField[];
	twice: ImportField[];
} {
	if (state.kind === 'skip') return { missing: [], twice: [] };
	const chosen = state.columns.filter((field): field is ImportField => field !== '');
	const twice = chosen.filter((field, i) => field !== 'remark' && chosen.indexOf(field) !== i);
	return {
		missing: REQUIRED[state.kind].filter((field) => !chosen.includes(field)),
		twice: [...new Set(twice)]
	};
}

/** One list value: its list, the category of a subcategory, its key. */
export const listKey = (value: {
	list: ImportList;
	key: string;
	parent_key?: string | null;
}): string => JSON.stringify([value.list, value.parent_key ?? null, value.key]);

export type ListChoices = Record<string, ListChoice>;

/** The list whose entries a list's entries belong to. */
const CHILD: Partial<Record<ImportList, ImportList>> = {
	category: 'subcategory',
	place: 'facility'
};

/**
 * Changes the choice of a value. A new choice of category forgets the choices of its subcategories, a new choice of
 * place those of its facilities: an entry chosen for one belongs to the one before.
 */
export function withListChoice(
	choices: ListChoices,
	value: ListValue,
	patch: Partial<Omit<ListChoice, 'list' | 'key' | 'parent_key'>>,
	replace = false
): ListChoices {
	const id = listKey(value);
	const base: ListChoice = replace
		? { list: value.list, key: value.key, parent_key: value.parent_key }
		: (choices[id] ?? { list: value.list, key: value.key, parent_key: value.parent_key });
	const next = { ...choices, [id]: { ...base, ...patch } };
	const child = CHILD[value.list];
	if (child && 'use_id' in patch) {
		for (const [other, choice] of Object.entries(next)) {
			if (choice.list === child && choice.parent_key === value.key) delete next[other];
		}
	}
	return next;
}

export const rowKey = (sheet: number, row: number): string => `${sheet}:${row}`;

export type BoxChoices = Record<string, BoxChoice>;

export type RowAction = 'keep' | 'renumber' | 'move' | 'exclude';

export interface RowDecision {
	action: RowAction;
	/** For `move`: the other product's description. */
	description?: string;
}

export function sheetsToImport(sheets: SheetState[]): SheetState[] {
	return sheets.filter((sheet) => sheet.kind !== 'skip');
}

/** The choices for the weapons and the ammunition of usage rows, by the key of the preview. */
export interface Matching {
	weapons: Record<string, WeaponChoice>;
	ammo: Record<string, AmmoChoice>;
}

export const noMatching = (): Matching => ({ weapons: {}, ammo: {} });

/**
 * The plan of the choices. Choices for rows that are no rows below a header of an ammunition sheet are left out, and
 * choices for weapons and ammunition when no sheet holds usage rows.
 */
export function buildPlan(
	sheets: SheetState[],
	lists: ListChoices,
	boxes: BoxChoices,
	matching: Matching = noMatching()
): PlanRequest {
	const taken = sheetsToImport(sheets);
	const headerOf = new Map(taken.map((s) => [s.sheet, Number(s.headerRow.trim()) || 0]));
	const ammo = new Set(taken.filter((s) => s.kind === 'ammo').map((s) => s.sheet));
	return {
		sheets: taken.map((s) => ({
			sheet: s.sheet,
			kind: s.kind as SheetKind,
			header_row: headerOf.get(s.sheet) ?? 0,
			columns: s.columns.flatMap((field, column) => (field === '' ? [] : [{ column, field }])),
			exclude_rows: [...s.excluded].sort((a, b) => a - b),
			import_again_rows: [...s.again].sort((a, b) => a - b)
		})),
		lists: Object.values(lists),
		boxes: Object.values(boxes).filter(
			(b) => ammo.has(b.sheet) && b.row > (headerOf.get(b.sheet) ?? 0)
		),
		...(taken.some((s) => s.kind === 'sessions')
			? { weapons: Object.values(matching.weapons), ammo: Object.values(matching.ammo) }
			: {})
	};
}

/**
 * What the preview proposed for each weapon and ammunition before the user chose for it: the choices offered name it
 * ("as proposed"), as for list values.
 */
export function collectMatching(
	known: { weapons: Record<string, WeaponPreview>; ammo: Record<string, AmmoPreview> },
	preview: ImportPreview,
	matching: Matching
): { weapons: Record<string, WeaponPreview>; ammo: Record<string, AmmoPreview> } {
	const weapons = { ...known.weapons };
	for (const weapon of preview.weapons) {
		if (!matching.weapons[weapon.key] || !weapons[weapon.key]) weapons[weapon.key] = weapon;
	}
	const ammo = { ...known.ammo };
	for (const one of preview.ammo) {
		if (!matching.ammo[one.key] || !ammo[one.key]) ammo[one.key] = one;
	}
	return { weapons, ammo };
}

/** What the user decided about one row. */
export function decisionOf(
	sheets: SheetState[],
	boxes: BoxChoices,
	sheet: number,
	row: number
): RowDecision {
	if (sheets.find((s) => s.sheet === sheet)?.excluded.includes(row)) return { action: 'exclude' };
	const choice = boxes[rowKey(sheet, row)];
	if (choice?.renumber) return { action: 'renumber' };
	if (choice?.description) return { action: 'move', description: choice.description };
	return { action: 'keep' };
}

/** A description the server takes for another product: it has a letter or a digit. */
export const usableDescription = (text: string): boolean => /[\p{L}\p{N}]/u.test(text);

/** Records a decision; `sheets` is changed in place (rows left out), the box choices are returned. */
export function decide(
	sheets: SheetState[],
	boxes: BoxChoices,
	sheet: number,
	row: number,
	decision: RowDecision
): BoxChoices {
	const state = sheets.find((s) => s.sheet === sheet);
	if (state) {
		state.excluded = state.excluded.filter((r) => r !== row);
		if (decision.action === 'exclude') state.excluded.push(row);
	}
	const next = { ...boxes };
	const id = rowKey(sheet, row);
	delete next[id];
	if (decision.action === 'renumber') next[id] = { sheet, row, renumber: true };
	const description = decision.description?.trim() ?? '';
	if (decision.action === 'move' && usableDescription(description)) {
		next[id] = { sheet, row, renumber: false, description };
	}
	return next;
}

/** A number two boxes of one product carry, kept on screen after it is resolved so the choice can be changed. */
export interface DuplicateGroup {
	id: string;
	brand: string;
	calibre: string;
	name: string;
	brandKey: string;
	calibreKey: string;
	boxNo: number;
	givenBefore: boolean;
	rows: { sheet: number; row: number }[];
}

export function collectDuplicates(
	known: DuplicateGroup[],
	preview: ImportPreview
): DuplicateGroup[] {
	const groups = known.map((g) => ({ ...g, rows: [...g.rows] }));
	for (const product of preview.products) {
		for (const duplicate of product.duplicates) {
			const id = JSON.stringify([
				product.brand_key,
				product.calibre_key,
				product.name,
				duplicate.box_no
			]);
			let group = groups.find((g) => g.id === id);
			if (!group) {
				group = {
					id,
					brand: product.brand,
					calibre: product.calibre,
					name: product.name,
					brandKey: product.brand_key,
					calibreKey: product.calibre_key,
					boxNo: duplicate.box_no,
					givenBefore: duplicate.given_before,
					rows: []
				};
				groups.push(group);
			}
			for (const at of duplicate.rows) {
				if (!group.rows.some((r) => r.sheet === at.sheet && r.row === at.row)) {
					group.rows.push({ sheet: at.sheet, row: at.row });
				}
			}
		}
	}
	return groups;
}

/** Whether a number of the group is still a duplicate in the latest preview. */
export function stillDuplicate(group: DuplicateGroup, preview: ImportPreview): boolean {
	return preview.products.some((product) =>
		product.duplicates.some((d) =>
			d.rows.some((at) => group.rows.some((r) => r.sheet === at.sheet && r.row === at.row))
		)
	);
}

export const openDuplicates = (preview: ImportPreview): number =>
	preview.products.reduce((sum, p) => sum + p.duplicates.length, 0);

/**
 * The preview's own proposal per value, as long as the user has not chosen for it: the choices offered name it ("as
 * proposed") while the preview shows what was chosen.
 */
export function collectDefaults(
	known: Record<string, ListValue>,
	preview: ImportPreview,
	choices: ListChoices
): Record<string, ListValue> {
	const next = { ...known };
	for (const value of preview.lists) {
		const id = listKey(value);
		if (!choices[id] || !next[id]) next[id] = value;
	}
	return next;
}

/*
 * The draft of the column mapping (src/lib/draft.ts): for a file uploaded again, e.g. after the upload expired or the
 * page was reloaded. Kept are only the choices per sheet (kind, header row, which column is which field) under a
 * fingerprint of the sheet names and headers; never the file, a cell, a list value or a description.
 */

/** A short hash of the sheet names and headers (FNV-1a): tells whether it is the same kind of file. */
export function fileSignature(info: UploadInfo): string {
	const text = JSON.stringify(
		info.sheets.map((s) => [s.name, s.columns, s.headers.map((h) => h.header)])
	);
	let hash = 0x811c9dc5;
	for (let i = 0; i < text.length; i++) {
		hash = Math.imul(hash ^ text.charCodeAt(i), 0x01000193) >>> 0;
	}
	return hash.toString(16);
}

export function storedMapping(info: UploadInfo, sheets: SheetState[]): string {
	return JSON.stringify({
		file: fileSignature(info),
		sheets: sheets.map(({ sheet, kind, headerRow, columns }) => ({
			sheet,
			kind,
			headerRow,
			columns
		}))
	});
}

/** The sheets with the stored mapping of the same kind of file; else as proposed. Anything odd is ignored. */
export function restoredMapping(
	info: UploadInfo,
	stored: string
): { sheets: SheetState[]; restored: boolean } {
	const sheets = initialSheets(info);
	const none = { sheets, restored: false };
	try {
		const parsed = JSON.parse(stored) as {
			file?: unknown;
			sheets?: Partial<SheetState>[];
		};
		if (parsed.file !== fileSignature(info) || !Array.isArray(parsed.sheets)) return none;
		let restored = false;
		for (const state of sheets) {
			const found = parsed.sheets.find((s) => s.sheet === state.sheet);
			const kind = found?.kind;
			if (
				!found ||
				(kind !== 'skip' && kind !== 'items' && kind !== 'ammo' && kind !== 'sessions')
			) {
				continue;
			}
			const columns = found.columns;
			if (!Array.isArray(columns) || columns.length !== state.columns.length) continue;
			const fits = columns.every(
				(field) => field === '' || (kind !== 'skip' && FIELDS[kind].includes(field))
			);
			if (!fits || typeof found.headerRow !== 'string') continue;
			const next = { ...state, kind, headerRow: found.headerRow, columns: [...columns] };
			restored ||= JSON.stringify(next) !== JSON.stringify(state);
			Object.assign(state, next);
		}
		return { sheets, restored };
	} catch {
		return none;
	}
}

/** The letter of a column as a spreadsheet program names it (0 is A, 26 is AA). */
export function columnLetter(column: number): string {
	let n = column;
	let letters = '';
	do {
		letters = String.fromCharCode(65 + (n % 26)) + letters;
		n = Math.floor(n / 26) - 1;
	} while (n >= 0);
	return letters;
}
