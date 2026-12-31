import { describe, expect, it } from 'vitest';
import type { SettlementView } from '#lib/api/client.ts';
import {
	copyText,
	eventInput,
	previewSettlement,
	quantityText,
	resultTable,
	type CostValues,
	type EventValues,
	type Person
} from './model.ts';

const people: Person[] = [
	{ key: 'me', id: 'me', name: '', self: true },
	{ key: 'b', id: 'b', name: 'Alex', self: false }
];

const rent: CostValues = {
	key: 'r',
	id: '',
	section: 'service',
	description: 'Standmiete',
	quantity: '1,5',
	price: '120',
	split: 'equal',
	excluded: [],
	amounts: {}
};

const values = (part: Partial<EventValues> = {}): EventValues => ({
	version: '3',
	name: 'Demo',
	date: '2026-09-12',
	place: '',
	facility: '',
	note: '',
	include: '1',
	people: JSON.stringify(people),
	rates: '{"w":"15"}',
	costs: JSON.stringify([rent]),
	prices: '{}',
	...part
});

const line = (total: number, shares: number[]) => ({ total_rappen: total, shares, checksum: 0 });
const sum = (total: number, shares: number[]) => ({ total_rappen: total, shares });

/** One box of 20 for 31.60, 8 rounds each, one weapon. */
const view: SettlementView = {
	participant_ids: ['me', 'b'],
	prep_include_self: true,
	shots: [8, 8],
	boxes: [
		{
			box_id: 'x',
			box_no: 1,
			product: 'Range',
			manufacturer: 'Demo',
			calibre: '9mm',
			rounds_initial: 20,
			rounds_used: 16,
			rounds_remaining: 4,
			price_rappen: null,
			price_typed: false,
			rounds: [8, 8],
			without_price: true,
			line: line(0, [0, 0])
		}
	],
	foreign: [],
	preparation_rates: [{ item_id: 'w', rate_rappen: 1500 }],
	preparation: line(1500, [750, 750]),
	cost_lines: [],
	subtotals: {
		ammunition: sum(0, [0, 0]),
		preparation: sum(1500, [750, 750]),
		services: sum(0, [0, 0]),
		other: sum(0, [0, 0])
	},
	total: sum(1500, [750, 750]),
	checksum: 0,
	unallocated: 0,
	complete: true
};

describe('the request of the event form', () => {
	it('keeps quantities in thousandths, ticks by position and typed prices', () => {
		const built = eventInput(
			values({
				costs: JSON.stringify([{ ...rent, excluded: ['b'] }]),
				prices: '{"x":"31,60","y":""}'
			}),
			['w']
		);
		expect(built.errors).toEqual({});
		expect(built.input.cost_lines?.[0]).toMatchObject({
			quantity_milli: 1500,
			unit_price_rappen: 12000,
			included: [true, false]
		});
		expect(built.input.prep_rates).toEqual([{ item_id: 'w', rate_rappen: 1500 }]);
		expect(built.input.box_prices).toEqual([{ box_id: 'x', price_rappen: 3160 }]);
		expect(built.input.version).toBe(3);
	});

	it('names what is missing or no number', () => {
		const built = eventInput(
			values({
				name: ' ',
				costs: JSON.stringify([{ ...rent, description: '', quantity: '', price: 'x' }])
			}),
			[]
		);
		expect(built.errors).toEqual({
			name: 'required',
			'cost_lines[0].description': 'required',
			'cost_lines[0].quantity_milli': 'required',
			'cost_lines[0].unit_price_rappen': 'invalid'
		});
	});
});

describe('the preview', () => {
	it('splits by the server’s shots with what is typed', () => {
		const settled = previewSettlement(view, values({ prices: '{"x":"31.60"}' }))!;
		expect(settled.boxes[0].shares).toEqual([1264, 1264]);
		expect(settled.total.shares).toEqual([1264 + 9000 + 750, 1264 + 9000 + 750]);
		const table = resultTable(
			view,
			{ box: () => 'box', foreign: (n) => n, preparation: 'prep' },
			settled,
			values()
		);
		expect(table.sections.map((s) => s.kind)).toEqual(['ammunition', 'preparation', 'services']);
	});

	it('gives a new participant nothing and keeps the others by their ID', () => {
		const more = [people[1], { key: 'n', id: '', name: 'Sam', self: false }, people[0]];
		const settled = previewSettlement(view, values({ people: JSON.stringify(more), costs: '[]' }))!;
		expect(settled.shots).toEqual([8, 0, 8]);
		expect(settled.total.shares).toEqual([750, 0, 750]);
	});
});

describe('the text to copy', () => {
	it('is the statement of flows 4', () => {
		const settled: SettlementView = {
			...view,
			shots: [68, 56],
			cost_lines: [
				{
					cost_line_id: 'r',
					section: 'service',
					description: 'Standmiete',
					quantity_milli: 1500,
					unit_price_rappen: 12000,
					split: 'equal',
					line: line(18000, [12000, 6000])
				}
			],
			subtotals: {
				...view.subtotals,
				ammunition: sum(9403, [5864, 3539]),
				preparation: sum(7500, [4891, 2609])
			},
			total: sum(34903, [22755, 12148])
		};
		const text = copyText(
			{ title: 'Schiessen', date: '2026-09-12', where: 'Schiessanlage Beispiel' },
			'Alex',
			1,
			settled,
			{
				shots: (name, shots) => `${name}: ${shots} Schuss`,
				ammunition: 'Munition',
				preparation: 'Material/Reinigung',
				total: 'Total'
			}
		);
		expect(text).toBe(
			[
				'Schiessen 12.09.2026, Schiessanlage Beispiel',
				'Alex: 56 Schuss',
				'Munition            CHF  35.39',
				'Standmiete          CHF  60.00',
				'Material/Reinigung  CHF  26.09',
				'Total               CHF 121.48'
			].join('\n')
		);
	});
});

it('writes a quantity without needless decimals', () => {
	expect([1500, 1000, 250, 0].map(quantityText)).toEqual(['1.5', '1', '0.25', '0']);
});
