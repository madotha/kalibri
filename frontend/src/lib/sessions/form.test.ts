import { describe, expect, it } from 'vitest';
import type { AmmoBox, AmmoType, Item, Lists, RangeSession } from '#lib/api/client.ts';
import {
	changed,
	emptyLine,
	FOREIGN,
	fixShortage,
	isSaved,
	newId,
	nextLine,
	isBlank,
	preview,
	fits,
	sessionInput,
	sortCalibres,
	sortProducts,
	stockBoxes,
	type LineValues
} from './form.ts';

const type = (id: string, calibre: string, rounds: number, reusable = false) =>
	({ id, calibre_id: calibre, rounds, reusable, name: id }) as AmmoType;
const box = (id: string, no: number, left: number, price: number | null = 1000) =>
	({
		id,
		ammo_type_id: 'p',
		purchase_date: '2026-01-01',
		box_no: no,
		rounds_initial: 50,
		rounds_remaining: left,
		price_rappen: price
	}) as AmmoBox;
const line = (part: Partial<LineValues>): LineValues => ({ ...emptyLine('k'), ...part });

describe('the order of the ammunition picker', () => {
	const lists = {
		calibres: [
			{ id: '76', accepts: ['70'] },
			{ id: '70', accepts: [] }
		]
	} as unknown as Lists;
	const gun = { calibre_ids: ['76'] } as Item;
	const types = [
		type('other', '9', 100),
		type('empty', '76', 0),
		type('shorter', '70', 100),
		type('own-old', '76', 100),
		type('own-used', '76', 100)
	];
	it('puts stock that fits first: own calibre, accepted, the rest, without stock last', () => {
		const sorted = sortProducts(types, gun, lists, ['own-used'], (t) => t.name);
		expect(sorted.map((t) => t.id)).toEqual(['own-used', 'own-old', 'shorter', 'other', 'empty']);
	});
	it('puts the calibres of the weapon first for foreign ammunition, and hints at the others', () => {
		const calibres = [{ id: '9' }, { id: '70' }, { id: '22' }, { id: '76' }];
		const ids = (weapon?: Item) => sortCalibres(calibres, weapon, lists).map((c) => c.id);
		expect(ids(gun)).toEqual(['76', '70', '9', '22']);
		expect(ids()).toEqual(['9', '70', '22', '76']);
		expect(['76', '70', '9', ''].map((c) => fits(c, gun, lists))).toEqual([
			true,
			true,
			false,
			true
		]);
		// A weapon that names no calibre has nothing to compare with.
		expect(fits('9', { calibre_ids: [] } as unknown as Item, lists)).toBe(true);
	});
});

describe('the box preview', () => {
	const types = [type('p', '9', 70)];
	const boxes = [box('a', 64, 50), box('b', 61, 20)];
	it('takes from the started box first, over all lines, and counts the cost', () => {
		const lines = [line({ ammo: 'p', shots: '30' }), line({ ammo: 'p', shots: '50' })];
		const [first, second] = preview(lines, types, boxes, null);
		expect(first?.takes.map((t) => [t.box.boxNo, t.rounds, t.held])).toEqual([
			[61, 20, 20],
			[64, 10, 50]
		]);
		expect(second?.takes.map((t) => [t.box.boxNo, t.rounds, t.held])).toEqual([[64, 40, 40]]);
		expect(second?.unallocated).toBe(10);
		expect(first?.cost).toBe(600);
	});
	it('takes no box for a session of the past (imported): it books no stock', () => {
		const history = { history: true, lines: [] } as unknown as RangeSession;
		const lines = [line({ ammo: 'p', shots: '30' })];
		expect(preview(lines, types, boxes, history)).toEqual([null]);
		expect(stockBoxes(boxes, history)).toEqual([]);
	});
});

describe('the request', () => {
	const types = [type('p', '9', 70)];
	const values = (lines: LineValues[]) => ({
		version: '0',
		date: '2026-12-30',
		place: '',
		facility: '',
		note: '',
		lines: JSON.stringify(lines),
		client_id: ''
	});
	it('leaves blank lines out and names errors by the line of the form', () => {
		const built = sessionInput(
			values([line({}), line({ ammo: 'p', shots: '10', chosen: { a: '4' } })]),
			types
		);
		expect(built.index).toEqual([1]);
		expect(built.errors).toEqual({ 'lines[1].boxes': 'sum' });
	});
	it('asks for a line', () => {
		expect(sessionInput(values([line({})]), types).errors).toEqual({ lines: 'required' });
	});
	it('forgets the chosen boxes with another product', () => {
		const next = changed(line({ ammo: 'p', chosen: { a: '4' }, keep: true }), { ammo: FOREIGN });
		expect([next.chosen, next.keep]).toEqual([{}, false]);
	});
	it('sees whether the saved session is what was sent, to replace an earlier try', () => {
		const { input } = sessionInput(values([line({ ammo: 'p', shots: '10' })]), types);
		const session = (shots: number) =>
			({
				date: '2026-12-30',
				lines: [{ ammo_type_id: 'p', shots, consumed: shots, approximate: false }]
			}) as unknown as RangeSession;
		expect([isSaved(session(10), input), isSaved(session(5), input)]).toEqual([true, false]);
	});
	it('sends defective rounds with their cause, and checks them', () => {
		const bolts = [...types, type('b', '9', 12, true)];
		const built = sessionInput(
			values([
				line({ ammo: 'p', shots: '48', defective: '2', cause: ' Zündversager ' }),
				line({ ammo: 'p', shots: '1', cause: 'Demo' }),
				line({ ammo: 'b', shots: '12', defective: '3', lost: '2' }),
				line({ ammo: 'p', shots: '1', defective: 'x' })
			]),
			bolts
		);
		expect(built.input.lines[0]).toMatchObject({ defective: 2, defect_cause: 'Zündversager' });
		expect(built.errors).toEqual({
			'lines[1].defective': 'required',
			'lines[2].defective': 'too_large',
			'lines[3].defective': 'invalid'
		});
	});
	it('takes the defective rounds from the boxes with the shots, and lowers the shots first', () => {
		const [taken] = preview(
			[line({ ammo: 'p', shots: '30', defective: '2' })],
			types,
			[box('a', 1, 50)],
			null
		);
		expect(taken?.takes.map((t) => t.rounds)).toEqual([32]);
		const [lowered] = fixShortage(
			[line({ ammo: 'p', shots: '80', defective: '5', cause: 'Demo' })],
			0,
			'lower',
			15,
			types,
			'P'
		);
		expect([lowered.shots, lowered.defective, lowered.cause]).toEqual(['65', '5', 'Demo']);
	});
	it('splits a shortage into a line of foreign ammunition', () => {
		const lines = fixShortage([line({ ammo: 'p', shots: '80' })], 0, 'foreign', 10, types, 'P');
		expect(lines.map((l) => [l.ammo, l.shots, l.foreignAmmo])).toEqual([
			['p', '70', ''],
			[FOREIGN, '10', 'P']
		]);
	});
});

describe('newId', () => {
	it('is a version 4 UUID', () => {
		expect(newId()).toMatch(
			/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/
		);
	});
});

describe('the next row of the table', () => {
	it('starts with the weapon above, which alone is not a line until something is chosen', () => {
		const next = nextLine(line({ weapon: 'w', ammo: 'p', shots: '5' }));
		expect(next).toMatchObject({ weapon: 'w', ammo: '', shots: '' });
		expect(isBlank(next)).toBe(true);
		expect(isBlank(changed(next, { shots: '1' }))).toBe(false);
		// Picked by hand, the weapon counts: the line is asked for the rest.
		expect(isBlank(changed(next, { weapon: 'x' }))).toBe(false);
	});
});
