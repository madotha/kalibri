import { describe, expect, it } from 'vitest';
import type { ImportPreview, ListValue, UploadInfo } from '../api/client.ts';
import {
	buildPlan,
	collectDefaults,
	collectDuplicates,
	columnLetter,
	columnProblems,
	decide,
	decisionOf,
	headerRowOf,
	initialSheets,
	listKey,
	restoredMapping,
	stillDuplicate,
	storedMapping,
	withListChoice
} from './plan.ts';

const upload = (): UploadInfo => ({
	id: 'u1',
	file_name: 'demo.xlsx',
	file_type: 'xlsx',
	idle_seconds: 1800,
	sheets: [
		{
			sheet: 0,
			name: 'Amunation',
			rows: 6,
			columns: 3,
			header_row: 1,
			kind: 'ammo',
			headers: [
				{ column: 0, header: 'Art', field: 'category' },
				{ column: 1, header: 'InvNr', field: 'box_no' },
				{ column: 2, header: 'Extra', field: null }
			]
		},
		{ sheet: 1, name: 'Abrechnung', rows: 3, columns: 1, header_row: 1, kind: null, headers: [] }
	]
});

const value = (over: Partial<ListValue> = {}): ListValue => ({
	list: 'category',
	key: 'messer',
	parent_key: null,
	name: 'Messer',
	rows: 1,
	action: 'create',
	...over
});

const preview = (duplicates: { box_no: number; rows: number[] }[]): ImportPreview => ({
	counts: { new: 0, imported_before: 0, excluded: 0, errors: 0, warnings: 0 },
	lists: [],
	weapons: [],
	ammo: [],
	sessions: 0,
	ready: false,
	sheets: [],
	products: [
		{
			brand: 'Demo',
			brand_key: 'demo',
			calibre: '9mm',
			calibre_key: '9mm',
			name: 'FMJ',
			spellings: [],
			action: 'create',
			boxes: 2,
			kept_numbers: 2,
			new_numbers: 0,
			next_box_no: 3,
			duplicates: duplicates.map((d) => ({
				box_no: d.box_no,
				given_before: false,
				rows: d.rows.map((row) => ({ sheet: 0, row }))
			}))
		}
	]
});

describe('the mapping', () => {
	it('starts with the proposals and leaves unknown sheets out', () => {
		const sheets = initialSheets(upload());
		expect(sheets.map((s) => s.kind)).toEqual(['ammo', 'skip']);
		expect(sheets[0].columns).toEqual(['category', 'box_no', '']);
	});

	it('names missing required fields and fields chosen twice', () => {
		const [sheet] = initialSheets(upload());
		sheet.columns = ['category', 'category', 'remark'];
		const problems = columnProblems(sheet);
		expect(problems.twice).toEqual(['category']);
		expect(problems.missing).toContain('rounds');
		sheet.columns = ['remark', 'remark', ''];
		expect(columnProblems(sheet).twice).toEqual([]);
	});

	it('takes only a row of the sheet as header row', () => {
		const info = upload();
		const [sheet] = initialSheets(info);
		for (const [typed, row] of [
			['1', 1],
			[' 6 ', 6],
			['7', null],
			['0', null],
			['x', null]
		] as const) {
			sheet.headerRow = typed;
			expect(headerRowOf(sheet, info.sheets[0])).toBe(row);
		}
	});

	it('is kept without any value of the file and comes back for the same kind of file', () => {
		const info = upload();
		const sheets = initialSheets(info);
		sheets[0].columns[2] = 'lot_no';
		sheets[0].excluded = [3];
		const stored = storedMapping(info, sheets);
		expect(stored).not.toMatch(/Amunation|Extra|InvNr|demo/);
		const again = restoredMapping(upload(), stored);
		expect(again.restored).toBe(true);
		expect(again.sheets[0].columns).toEqual(['category', 'box_no', 'lot_no']);
		expect(again.sheets[0].excluded).toEqual([]);
		const other = upload();
		other.sheets[0].headers[2].header = 'Lot';
		expect(restoredMapping(other, stored).restored).toBe(false);
		expect(restoredMapping(info, 'not json').restored).toBe(false);
		const odd = stored.replace('lot_no', 'serial_number');
		expect(restoredMapping(upload(), odd).sheets[0].columns[2]).toBe('');
	});

	it('names columns like a spreadsheet program', () => {
		expect([0, 25, 26, 51, 52].map(columnLetter)).toEqual(['A', 'Z', 'AA', 'AZ', 'BA']);
	});
});

describe('the plan', () => {
	it('sends the sheets to import with their columns and choices', () => {
		const sheets = initialSheets(upload());
		let boxes = decide(sheets, {}, 0, 5, { action: 'renumber' });
		boxes = decide(sheets, boxes, 0, 3, { action: 'exclude' });
		boxes = decide(sheets, boxes, 0, 4, { action: 'move', description: ' FMJ B ' });
		const plan = buildPlan(sheets, {}, boxes);
		expect(plan.sheets).toEqual([
			{
				sheet: 0,
				kind: 'ammo',
				header_row: 1,
				columns: [
					{ column: 0, field: 'category' },
					{ column: 1, field: 'box_no' }
				],
				exclude_rows: [3],
				import_again_rows: []
			}
		]);
		expect(plan.boxes).toEqual([
			{ sheet: 0, row: 5, renumber: true },
			{ sheet: 0, row: 4, renumber: false, description: 'FMJ B' }
		]);
	});

	it('sends the choices for weapons and ammunition only with a usage sheet', () => {
		const sheets = initialSheets(upload());
		const matching = {
			weapons: { w1: { key: 'w1', action: 'create_borrowed' as const } },
			ammo: { a1: { key: 'a1', ammo_type_id: null } }
		};
		expect(buildPlan(sheets, {}, {}, matching)).not.toHaveProperty('weapons');
		sheets[0].kind = 'sessions';
		const plan = buildPlan(sheets, {}, {}, matching);
		expect([plan.weapons, plan.ammo]).toEqual([
			[{ key: 'w1', action: 'create_borrowed' }],
			[{ key: 'a1', ammo_type_id: null }]
		]);
	});

	it('leaves out choices for boxes of sheets that are no ammunition sheet any more', () => {
		const sheets = initialSheets(upload());
		const boxes = decide(sheets, {}, 0, 5, { action: 'renumber' });
		sheets[0].kind = 'items';
		expect(buildPlan(sheets, {}, boxes).boxes).toEqual([]);
	});

	it('records one decision per row and takes it back', () => {
		const sheets = initialSheets(upload());
		let boxes = decide(sheets, {}, 0, 5, { action: 'exclude' });
		expect(decisionOf(sheets, boxes, 0, 5).action).toBe('exclude');
		boxes = decide(sheets, boxes, 0, 5, { action: 'renumber' });
		expect(sheets[0].excluded).toEqual([]);
		expect(decisionOf(sheets, boxes, 0, 5).action).toBe('renumber');
		boxes = decide(sheets, boxes, 0, 5, { action: 'move', description: '--' });
		expect(boxes).toEqual({});
	});

	it('forgets the subcategory choices of a category chosen anew', () => {
		const sub = value({ list: 'subcategory', key: 'dolch', parent_key: 'messer' });
		let choices = withListChoice({}, sub, { use_id: 'a' });
		choices = withListChoice(choices, value(), { category_kind: 'blade' });
		expect(Object.keys(choices)).toHaveLength(2);
		choices = withListChoice(choices, value(), { use_id: 'b' });
		expect(Object.keys(choices)).toEqual([listKey(value())]);
		expect(choices[listKey(value())]).toMatchObject({ use_id: 'b', category_kind: 'blade' });
		choices = withListChoice(choices, value(), {}, true);
		expect(choices[listKey(value())]).toEqual({
			list: 'category',
			key: 'messer',
			parent_key: null
		});
	});

	it('keeps the first proposal of a value once it is chosen for', () => {
		const alias = value({ action: 'alias' });
		const first = collectDefaults({}, { ...preview([]), lists: [alias] }, {});
		const choices = withListChoice({}, alias, { take_proposal: false });
		const later = collectDefaults(first, { ...preview([]), lists: [value()] }, choices);
		expect(later[listKey(alias)].action).toBe('alias');
	});

	it('keeps a duplicate on screen after it is resolved', () => {
		const before = preview([{ box_no: 2, rows: [3, 5] }]);
		const groups = collectDuplicates([], before);
		expect(groups).toHaveLength(1);
		expect(stillDuplicate(groups[0], before)).toBe(true);
		const after = preview([]);
		expect(collectDuplicates(groups, after)).toEqual(groups);
		expect(stillDuplicate(groups[0], after)).toBe(false);
	});
});
