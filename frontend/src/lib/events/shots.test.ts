import { describe, expect, it } from 'vitest';
import type { AmmoType, RangeSession, SessionLine } from '#lib/api/client.ts';
import { emptyCell, emptyRow, KEPT, sessionRows, shotsInput, type ShotRow } from './shots.ts';

const types = [{ id: 'a', reusable: false }] as AmmoType[];
const values = {
	version: '0',
	date: '2026-09-12',
	place: '',
	facility: '',
	note: '',
	lines: '',
	client_id: ''
};
const cell = (shots: string, part = {}) => ({ ...emptyCell(), shots, ...part });

const saved = (id: string, participant: string, part: Partial<SessionLine> = {}): SessionLine =>
	({
		id,
		participant_id: participant,
		item_id: 'w',
		ammo_type_id: 'a',
		shots: 5,
		consumed: 5,
		defective: 0,
		approximate: false,
		boxes: [],
		chosen_boxes: null,
		unallocated: 0,
		...part
	}) as SessionLine;

describe('the matrix', () => {
	it('gives one line per filled cell, with its participant and the row’s box', () => {
		const row: ShotRow = {
			...emptyRow('r'),
			ammo: 'a',
			box: 'x',
			cells: { me: cell('8'), b: cell('', { defective: '1' }), c: cell('0') }
		};
		const built = shotsInput([row], ['me', 'b', 'c'], types, values);
		expect(built.errors).toEqual({});
		expect(built.lines.map((l) => [l.participant_id, l.shots, l.defective, l.boxes])).toEqual([
			['me', 8, 0, [{ box_id: 'x', rounds: 8 }]],
			['b', 0, 1, [{ box_id: 'x', rounds: 1 }]]
		]);
	});

	it('puts errors at the row or the cell, and wants at least one shot', () => {
		const rows = [{ ...emptyRow('r'), cells: { b: cell('x') } }];
		expect(shotsInput(rows, ['me', 'b'], types, values).errors).toEqual({
			'rows[0].cells.b.shots': 'invalid',
			'rows[0].ammo_type_id': 'required'
		});
		expect(shotsInput([emptyRow('r')], ['me'], types, values).errors).toEqual({
			lines: 'required'
		});
	});

	it('loses no saved line: same weapon and ammunition share a row, a second line gets its own', () => {
		const session = {
			lines: [
				saved('1', 'me'),
				saved('2', 'b', { note: 'kept' }),
				saved('3', 'b'),
				saved('4', 'me', {
					chosen_boxes: [
						{ box_id: 'x', rounds: 2 },
						{ box_id: 'y', rounds: 3 }
					]
				})
			]
		} as RangeSession;
		const rows = sessionRows(session, types);
		expect(rows.map((r) => [r.box, Object.keys(r.cells)])).toEqual([
			['', ['me', 'b']],
			['', ['b']],
			[KEPT, ['me']]
		]);
		const built = shotsInput(rows, ['me', 'b'], types, values);
		expect(built.lines.map((l) => l.id)).toEqual(['1', '2', '3', '4']);
		expect(built.lines[1].note).toBe('kept');
		expect(built.lines[3].boxes).toEqual([
			{ box_id: 'x', rounds: 2 },
			{ box_id: 'y', rounds: 3 }
		]);
	});
});
