import { beforeEach, describe, expect, it, vi } from 'vitest';
import { FormDraft } from './draft.svelte.ts';

const entries = new Map<string, string>();
const storage = {
	get length() {
		return entries.size;
	},
	key: (index: number) => [...entries.keys()][index] ?? null,
	getItem: (key: string) => entries.get(key) ?? null,
	setItem: (key: string, value: string) => void entries.set(key, value),
	removeItem: (key: string) => void entries.delete(key)
};

const KEY = 'kalibri.draft.mia.item.new';
const empty = { model: '', vendor_id: '', version: '0' };

/**
 * A draft as a form makes it. The tests run without a browser, where Svelte runs no effects: `keep()` is what the
 * draft's effect calls after every change (the browser test of the items form covers that wiring).
 */
const make = (initial = empty, accept?: (draft: typeof empty, initial: typeof empty) => boolean) =>
	new FormDraft('mia', 'item.new', initial, accept);

beforeEach(() => {
	entries.clear();
	vi.stubGlobal('localStorage', storage);
});

describe('FormDraft', () => {
	it('keeps what is typed and starts from it next time', () => {
		const draft = make();
		expect(entries.size).toBe(0);
		draft.values.model = 'Demo P1';
		draft.keep();
		expect(JSON.parse(entries.get(KEY) ?? '')).toEqual({ ...empty, model: 'Demo P1' });
		expect(make().values.model).toBe('Demo P1');
	});

	it('typed back to the start, saved or discarded: no draft', () => {
		const draft = make();
		draft.values.model = 'Demo P1';
		draft.keep();
		draft.values.model = '';
		draft.keep();
		expect(entries.size).toBe(0);
		draft.values.model = 'Demo P2';
		draft.keep();
		draft.discard();
		draft.keep();
		expect(draft.values).toEqual(empty);
		expect(entries.size).toBe(0);
		draft.values.model = 'Demo P3';
		draft.keep();
		// "Save and next": the form starts again with what it keeps.
		draft.saved({ ...empty, vendor_id: 'v1' });
		draft.keep();
		expect(draft.values).toEqual({ ...empty, vendor_id: 'v1' });
		expect(draft.changed).toBe(false);
		expect(entries.size).toBe(0);
	});

	it('a class A value handed over never reaches the device', () => {
		const draft = make();
		Object.assign(draft.values, { model: 'Demo P1', serial_number: 'DEMO-4711', notes: 'x' });
		draft.keep();
		expect(entries.get(KEY)).not.toContain('DEMO-4711');
		expect(JSON.parse(entries.get(KEY) ?? '')).toEqual({ ...empty, model: 'Demo P1' });
	});

	it('a draft the form does not accept (an older version) is not used', () => {
		entries.set(KEY, JSON.stringify({ ...empty, model: 'old', version: '3' }));
		const draft = make({ ...empty, version: '4' }, (d, i) => d.version === i.version);
		expect(draft.values.model).toBe('');
	});
});
