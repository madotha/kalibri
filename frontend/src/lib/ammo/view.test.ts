import { describe, expect, it } from 'vitest';
import type { AmmoBox, AmmoType } from '#lib/api/client.ts';
import {
	countedBoxes,
	emptyLine,
	firstNumbers,
	lastVendor,
	oldestBoxes,
	pricePreview,
	purchaseInput,
	readLines,
	withMode,
	type LineValues
} from './view.ts';

const box = (id: string, part: Partial<AmmoBox> = {}): AmmoBox => ({
	id,
	ammo_type_id: 'p',
	calibre_id: 'c',
	box_no: 1,
	purchase_id: 'u',
	purchase_date: '2026-01-02',
	rounds_initial: 50,
	rounds_remaining: 50,
	rounds_used: 0,
	state: 'sealed',
	version: 1,
	created_at: '2026-01-02T10:00:00Z',
	updated_at: '2026-01-02T10:00:00Z',
	...part
});
const line = (part: Partial<LineValues>): LineValues => ({
	...emptyLine(),
	type: 'p',
	rounds: '50',
	...part
});
const header = { date: '2026-12-29', vendor_id: '', shipping: '', note: '' };

describe('boxes', () => {
	it('marks the oldest box with rounds left of a product with several', () => {
		const boxes = [
			box('new', { purchase_date: '2026-03-01', box_no: 1 }),
			box('old', { box_no: 3 }),
			box('old-later-number', { box_no: 4 }),
			box('empty', { box_no: 2, rounds_remaining: 0 }),
			box('alone', { ammo_type_id: 'q' })
		];
		expect([...oldestBoxes(boxes)]).toEqual(['old']);
	});

	it('takes the vendor of the box recorded last', () => {
		const boxes = [
			box('b', { created_at: '2026-02-01T10:00:00Z', vendor_id: 'second' }),
			box('a', { created_at: '2026-01-01T10:00:00Z', vendor_id: 'first' })
		];
		expect(lastVendor(boxes)).toBe('second');
		expect(lastVendor([])).toBe('');
	});

	it('gives the lines of one product consecutive numbers', () => {
		const types = [{ id: 'p', next_box_no: 65 } as AmmoType];
		const lines = [line({ boxes: '10' }), line({ boxes: '2' }), line({ type: '' })];
		expect(firstNumbers(lines, types)).toEqual([65, 75, null]);
	});
});

describe('price', () => {
	it('shows the other forms, splitting a total by largest remainder', () => {
		expect(pricePreview(line({ boxes: '3', price: '10', mode: 'total' }))).toEqual({
			boxMin: 333,
			boxMax: 334,
			perRound: 67,
			total: 1000
		});
		expect(pricePreview(line({ boxes: '2', price: '0,285', mode: 'round' }))?.total).toBe(2850);
		expect(pricePreview(line({ price: '1', unknown: 'yes' }))).toBeNull();
	});

	it('converts what is typed when the form is switched', () => {
		const typed = line({ boxes: '10', price: '14.25' });
		expect(withMode(typed, 'round').price).toBe('0.285');
		expect(withMode(typed, 'total').price).toBe('142.50');
	});
});

describe('purchaseInput', () => {
	it('sends each form of price, and none when unknown or empty', () => {
		const lines = [
			line({ price: '14,25' }),
			line({ price: '0.285', mode: 'round' }),
			line({ boxes: '10', price: '142.50', mode: 'total' }),
			line({ price: '9', unknown: 'yes' }),
			line({ price: '' })
		];
		const { input, errors } = purchaseInput(header, lines);
		expect(errors).toEqual({});
		expect(input.lines.map((l) => l.price)).toEqual([
			{ per_box: 1425 },
			{ per_round: 285 },
			{ total: 14250 },
			null,
			null
		]);
	});

	it('names what cannot be read as the server would', () => {
		const lines = [
			line({ type: '', boxes: '0', rounds: 'x', price: 'abc' }),
			line({ boxes: '1000' }),
			line({ boxes: '1' })
		];
		expect(purchaseInput({ ...header, shipping: '1,234' }, lines).errors).toEqual({
			'lines[0].ammo_type_id': 'required',
			'lines[0].boxes': 'invalid',
			'lines[0].rounds_per_box': 'invalid',
			'lines[0].price': 'invalid',
			lines: 'too_many_boxes',
			shipping_rappen: 'invalid'
		});
	});

	it('reads a broken draft as one empty line', () => {
		expect(readLines('{')).toEqual([emptyLine()]);
		expect(readLines('[{"boxes":"3"}]')[0]).toMatchObject({ boxes: '3', mode: 'box' });
	});
});

describe('stock count', () => {
	it('sends only the boxes that differ from what was shown', () => {
		const boxes = [box('same'), box('less'), box('over'), box('untouched')];
		const counts = {
			same: { counted: '50', before: 50 },
			less: { counted: '20', before: 40 },
			over: { counted: '51', before: 50 }
		};
		expect(countedBoxes(boxes, counts)).toEqual({
			counted: [{ box_id: 'less', rounds_before: 40, counted: 20 }],
			errors: { over: 'out_of_box' }
		});
	});
});
