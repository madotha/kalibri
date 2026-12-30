/*
 * The keyboard of the editable table (EditableTable.svelte, concept/flows.md 3.2) without the page: which key does
 * what, given where the focus is. The cells always hold their field, so Tab stays the browser's own.
 */

export type GridAction =
	/** To the same column of another row. */
	| { kind: 'row'; row: number }
	/** To the field or button before or after in the same row. */
	| { kind: 'field'; step: -1 | 1 }
	| { kind: 'add' }
	| { kind: 'remove' }
	/** Nothing moves, but the key must not do what it would do otherwise (submit the form). */
	| { kind: 'stay' };

export interface GridKey {
	key: string;
	ctrlKey?: boolean;
	metaKey?: boolean;
	altKey?: boolean;
	shiftKey?: boolean;
}

export interface GridPlace {
	row: number;
	rows: number;
	/** A button, or a text field with its selection. */
	text: { start: number; end: number; length: number } | null;
}

/**
 * What the key does in the table; null: the browser's own. Ctrl or ⌘ with Enter belongs to the form (save). Left and
 * right move within the text first, and leave the field from its end or when all of it is marked (as after moving
 * into it).
 */
export function gridAction(event: GridKey, place: GridPlace): GridAction | null {
	const { key } = event;
	const { row, rows, text } = place;
	if (event.altKey && event.shiftKey && (key === 'Delete' || key === 'Backspace')) {
		return { kind: 'remove' };
	}
	if (event.ctrlKey || event.metaKey || event.altKey) return null;
	const to = (next: number): GridAction =>
		next >= 0 && next < rows ? { kind: 'row', row: next } : { kind: 'stay' };
	if (key === 'Enter') {
		// A button acts itself.
		if (!text) return null;
		if (event.shiftKey) return to(row - 1);
		return row === rows - 1 ? { kind: 'add' } : to(row + 1);
	}
	if (event.shiftKey) return null;
	if (key === 'ArrowUp') return to(row - 1);
	if (key === 'ArrowDown') return to(row + 1);
	if (key === 'ArrowLeft' || key === 'ArrowRight') {
		const step = key === 'ArrowLeft' ? -1 : 1;
		if (!text) return { kind: 'field', step };
		const all = text.start === 0 && text.end === text.length;
		const edge = step < 0 ? 0 : text.length;
		return all || (text.start === edge && text.end === edge) ? { kind: 'field', step } : null;
	}
	return null;
}
