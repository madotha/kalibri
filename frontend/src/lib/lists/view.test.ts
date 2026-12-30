import { render } from 'svelte/server';
import { describe, expect, it } from 'vitest';
import type { Facility, Lists, Place } from '#lib/api/client.ts';
import PlacePicker from './PlacePicker.svelte';
import { facilitiesOf, mergeTargets, pickable } from './view.ts';

const place = (id: string, hidden = false): Place => ({
	id,
	name: `Demo ${id}`,
	note: null,
	hidden,
	version: 1
});
const facility = (id: string, place_id: string): Facility => ({
	id,
	place_id,
	name: `Demo ${id}`,
	rate_rappen: null,
	note: null,
	hidden: false,
	version: 1
});

const places = [place('a'), place('b', true)];
const facilities = [facility('1', 'a'), facility('2', 'b'), facility('3', 'a')];

describe('places and facilities', () => {
	it('offers no hidden entry unless it is the picked one', () => {
		expect(pickable(places, null).map((o) => o.id)).toEqual(['a']);
		expect(pickable(places, 'b').map((o) => o.id)).toEqual(['a', 'b']);
	});

	it('offers and merges facilities within their place only', () => {
		expect(facilitiesOf(facilities, 'a').map((f) => f.id)).toEqual(['1', '3']);
		expect(facilitiesOf(facilities, null)).toEqual([]);
		const lists = { facilities } as unknown as Lists;
		expect(mergeTargets(lists, 'facilities', facilities[0]).map((f) => f.id)).toEqual(['3']);
	});

	it('the picker asks for a facility only once a place is picked', () => {
		const props = { places, facilities, facility: null, onpick: () => {}, reload: async () => {} };
		const without = render(PlacePicker, { props: { ...props, place: null } }).body;
		expect(without.match(/role="combobox"/g)).toHaveLength(1);
		const picked = render(PlacePicker, { props: { ...props, place: 'a', facility: '3' } }).body;
		expect(picked.match(/role="combobox"/g)).toHaveLength(2);
		expect(picked).toContain('value="Demo a"');
		expect(picked).toContain('value="Demo 3"');
	});
});
