import { describe, expect, it } from 'vitest';
import type { Item, Lists } from '#lib/api/client.ts';
import { m } from '#lib/paraglide/messages.js';
import { groupItems, itemInput, itemName, itemValues, nextValues, sortItems } from './view.ts';

const lists = {
	categories: [
		{
			id: 'c-gun',
			scope: 'item',
			name: 'Schusswaffe',
			kind: 'shooting',
			hidden: false,
			version: 1
		},
		{ id: 'c-knife', scope: 'item', name: 'Messer', kind: 'blade', hidden: false, version: 1 },
		{ id: 'c-ammo', scope: 'ammo', name: 'Pistolenpatrone', hidden: false, version: 1 }
	],
	subcategories: [],
	manufacturers: [{ id: 'm1', name: 'Demo Arms', hidden: false, version: 1 }],
	vendors: [],
	calibres: []
} as unknown as Lists;

function item(over: Partial<Item>): Item {
	return {
		id: 'i',
		category_id: 'c-gun',
		kind: 'shooting',
		model: 'P1',
		quantity: 1,
		calibre_ids: [],
		ownership: 'own',
		has_serial_number: false,
		serial_duplicates: [],
		accessory_count: 0,
		has_notes: false,
		has_lender: false,
		round_count_start: 0,
		history_unknown: false,
		round_count: 0,
		rounds_approximate: false,
		to_complete: false,
		status: 'active',
		version: 1,
		created_at: '2026-12-29T10:00:00Z',
		updated_at: '2026-12-29T10:00:00Z',
		...over
	};
}

describe('the list', () => {
	it('groups by Art in the order of the lists, then "Leihwaffen" and "Archiv"', () => {
		const groups = groupItems(
			[
				item({ id: 'archived', status: 'disposed', ownership: 'borrowed' }),
				item({ id: 'rifle', ownership: 'borrowed' }),
				item({ id: 'knife', category_id: 'c-knife', kind: 'blade' }),
				item({ id: 'pistol' })
			],
			lists
		);
		expect(groups.map((g) => [g.title, g.items.map((i) => i.id)])).toEqual([
			['Schusswaffe', ['pistol']],
			['Messer', ['knife']],
			[m.items_group_borrowed(), ['rifle']],
			[m.items_group_archive(), ['archived']]
		]);
	});

	it('names an item by manufacturer and model, in discreet mode by label or model only', () => {
		const pistol = item({ manufacturer_id: 'm1', label: 'W-012' });
		expect(itemName(pistol, lists, false)).toBe('Demo Arms P1');
		expect(itemName(pistol, lists, true)).toBe('W-012');
		expect(itemName(item({ manufacturer_id: 'm1' }), lists, true)).toBe('P1');
	});

	it('sorts by name, newest purchase or highest price; unknown last', () => {
		const a = item({ id: 'a', model: 'A', purchase_date: '2024-01-01', paid_price_rappen: 100 });
		const b = item({ id: 'b', model: 'B', purchase_date: null, paid_price_rappen: 900 });
		const c = item({ id: 'c', model: 'C', purchase_date: '2026-01-01', paid_price_rappen: null });
		const ids = (sort: 'name' | 'date' | 'price') =>
			sortItems([c, b, a], sort, (i) => i.model).map((i) => i.id);
		expect(ids('name')).toEqual(['a', 'b', 'c']);
		expect(ids('date')).toEqual(['c', 'a', 'b']);
		expect(ids('price')).toEqual(['b', 'a', 'c']);
	});

	it('sorts by last use and by round count; never used last', () => {
		const a = item({ id: 'a', model: 'a', round_count: 5 });
		const b = item({ id: 'b', model: 'b', round_count: 20, last_used: '2026-01-02' });
		const c = item({ id: 'c', model: 'c', last_used: '2026-03-04' });
		const ids = (sort: 'used' | 'rounds') =>
			sortItems([a, b, c], sort, (i) => i.model).map((i) => i.id);
		expect(ids('used')).toEqual(['c', 'b', 'a']);
		expect(ids('rounds')).toEqual(['b', 'a', 'c']);
	});
});

describe('the form', () => {
	const typed = { ...itemValues(null), category_id: 'c-gun', model: ' P1 ', paid_price: "1'234,5" };

	it('reads money as whole Rappen and names what it cannot read', () => {
		const { input, errors } = itemInput(
			{ ...typed, list_price: '12.345', quantity: 'x' },
			{},
			'shooting',
			true
		);
		expect(input.model).toBe('P1');
		expect(input.paid_price_rappen).toBe(123450);
		expect(errors).toEqual({ list_price_rappen: 'invalid', quantity: 'invalid' });
		expect(input.version).toBeUndefined();
		expect(itemInput(itemValues(null), {}, null, true).errors).toEqual({
			category_id: 'required',
			model: 'required'
		});
	});

	it('leaves out a class A field it was not given, so the stored value stays', () => {
		const { input } = itemInput({ ...typed, version: '4' }, {}, 'shooting', false);
		expect(input).not.toHaveProperty('serial_number');
		expect(input).not.toHaveProperty('notes');
		expect(input).not.toHaveProperty('lender');
		expect(input.version).toBe(4);
		const cleared = itemInput(typed, { serial_number: ' DEMO-1 ', notes: '' }, 'shooting', true);
		expect(cleared.input.serial_number).toBe('DEMO-1');
		expect(cleared.input.notes).toBe('');
	});

	it('sends the lender only for a borrowed item, and calibres only where they belong', () => {
		const own = itemInput({ ...typed, calibre_ids: 'k1,k2' }, { lender: 'Demo' }, 'shooting', true);
		expect(own.input).not.toHaveProperty('lender');
		expect(own.input.calibre_ids).toEqual(['k1', 'k2']);
		const borrowed = itemInput(
			{ ...typed, ownership: 'borrowed' },
			{ lender: 'Demo' },
			'shooting',
			true
		);
		expect(borrowed.input.lender).toBe('Demo');
		const knife = itemInput({ ...typed, calibre_ids: 'k1' }, {}, 'blade', true);
		expect(knife.input.calibre_ids).toEqual([]);
	});

	it('"save and next" keeps the Art, the vendor and the date, nothing else', () => {
		const next = nextValues({ ...typed, vendor_id: 'v', purchase_date: '2026-12-29' });
		expect(next).toEqual({
			...itemValues(null),
			category_id: 'c-gun',
			vendor_id: 'v',
			purchase_date: '2026-12-29'
		});
	});

	it('shows a stored item as it is, without any class A value', () => {
		const values = itemValues(
			item({ paid_price_rappen: 85000, has_serial_number: true, history_unknown: true })
		);
		expect(values.paid_price).toBe('850.00');
		expect(values.history_unknown).toBe('yes');
		expect(Object.keys(values)).not.toContain('serial_number');
	});
});

describe('a new accessory on a weapon', () => {
	const values = { ...itemValues(null), category_id: 'c', model: 'Demo Scope', mount_host_id: 'w' };

	it('is assigned from its purchase date', () => {
		const dated = { ...values, purchase_date: '2026-03-01' };
		expect(itemInput(dated, {}, 'accessory', true).input.mount).toEqual({
			host_id: 'w',
			on: '2026-03-01'
		});
	});

	it('is not sent for another Art or an item that exists', () => {
		expect(itemInput(values, {}, 'tool', true).input.mount).toBeUndefined();
		expect(itemInput(values, {}, 'accessory', false).input.mount).toBeUndefined();
	});
});
