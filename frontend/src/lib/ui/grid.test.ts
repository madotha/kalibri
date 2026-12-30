import { describe, expect, it } from 'vitest';
import { gridAction, type GridKey, type GridPlace } from './grid.ts';

const text = (start: number, end = start, length = 4) => ({ start, end, length });
const at = (row: number, field: GridPlace['text'] = text(4), rows = 3): GridPlace => ({
	row,
	rows,
	text: field
});
const act = (key: string, place: GridPlace, mods: Partial<GridKey> = {}) =>
	gridAction({ key, ...mods }, place);

describe('the keys of the editable table', () => {
	it('adds a row with Enter in the last one, else goes down; Shift goes up', () => {
		expect(act('Enter', at(2))).toEqual({ kind: 'add' });
		expect(act('Enter', at(0))).toEqual({ kind: 'row', row: 1 });
		expect(act('Enter', at(2), { shiftKey: true })).toEqual({ kind: 'row', row: 1 });
		// Never the form's own submit on Enter.
		expect(act('Enter', at(0), { shiftKey: true })).toEqual({ kind: 'stay' });
	});

	it('leaves a button its Enter, and Ctrl or ⌘ with Enter to the form', () => {
		expect(act('Enter', at(2, null))).toBeNull();
		expect(act('Enter', at(2), { ctrlKey: true })).toBeNull();
		expect(act('Enter', at(2), { metaKey: true })).toBeNull();
	});

	it('moves between rows with up and down, and stops at the ends', () => {
		expect(act('ArrowDown', at(1))).toEqual({ kind: 'row', row: 2 });
		expect(act('ArrowUp', at(1, null))).toEqual({ kind: 'row', row: 0 });
		expect(act('ArrowUp', at(0))).toEqual({ kind: 'stay' });
		expect(act('ArrowDown', at(2))).toEqual({ kind: 'stay' });
	});

	it('leaves a field with left and right only from its end, or with all marked', () => {
		expect(act('ArrowLeft', at(0, text(0)))).toEqual({ kind: 'field', step: -1 });
		expect(act('ArrowLeft', at(0, text(2)))).toBeNull();
		expect(act('ArrowRight', at(0, text(4)))).toEqual({ kind: 'field', step: 1 });
		expect(act('ArrowRight', at(0, text(0)))).toBeNull();
		expect(act('ArrowRight', at(0, text(0, 4)))).toEqual({ kind: 'field', step: 1 });
		expect(act('ArrowLeft', at(0, text(1, 3)))).toBeNull();
		expect(act('ArrowRight', at(0, text(0, 0, 0)))).toEqual({ kind: 'field', step: 1 });
		expect(act('ArrowLeft', at(0, null))).toEqual({ kind: 'field', step: -1 });
	});

	it('removes a row with Alt, Shift and a delete key only', () => {
		const chord = { altKey: true, shiftKey: true };
		expect(act('Delete', at(1), chord)).toEqual({ kind: 'remove' });
		expect(act('Backspace', at(1), chord)).toEqual({ kind: 'remove' });
		expect(act('Delete', at(1))).toBeNull();
		expect(act('Backspace', at(1), { ctrlKey: true })).toBeNull();
	});

	it('leaves the rest to the browser', () => {
		for (const key of ['Tab', 'Escape', 'a', 'Home']) expect(act(key, at(0))).toBeNull();
		expect(act('ArrowDown', at(0), { shiftKey: true })).toBeNull();
	});
});
