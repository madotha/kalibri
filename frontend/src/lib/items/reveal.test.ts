import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiError, type ItemSensitive } from '#lib/api/client.ts';
import { Reveal, SHOWN_FOR_MS, type Shown } from './reveal.ts';

const values: ItemSensitive = {
	serial_number: { state: 'readable', value: 'DEMO-4711' },
	notes: { state: 'unreadable' },
	lender: null
};

let seen: Shown[] = [];
const make = (field: keyof ItemSensitive, fetch = () => Promise.resolve(values)) =>
	new Reveal(fetch, field, (shown) => seen.push(shown));

beforeEach(() => {
	seen = [];
	vi.useFakeTimers();
});
afterEach(() => vi.useRealTimers());

describe('a revealed value', () => {
	it('is shown on a tap and dropped again after 30 seconds', async () => {
		const reveal = make('serial_number');
		await reveal.show();
		expect(reveal.shown).toEqual({ state: 'readable', value: 'DEMO-4711' });
		vi.advanceTimersByTime(SHOWN_FOR_MS - 1);
		expect(reveal.shown.state).toBe('readable');
		vi.advanceTimersByTime(1);
		expect(reveal.shown).toEqual({ state: 'masked' });
		expect(seen.map((s) => s.state)).toEqual(['loading', 'readable', 'masked']);
	});

	it('is dropped at once when hidden, and an answer after that is not shown', async () => {
		let answer!: (v: ItemSensitive) => void;
		const late = make('serial_number', () => new Promise((resolve) => (answer = resolve)));
		const showing = late.show();
		late.hide();
		answer(values);
		await showing;
		expect(late.shown).toEqual({ state: 'masked' });
		const reveal = make('serial_number');
		await reveal.show();
		reveal.hide();
		expect(reveal.shown).toEqual({ state: 'masked' });
		// No timer left behind.
		expect(vi.getTimerCount()).toBe(0);
	});

	it('says "unreadable" and "none" as such', async () => {
		const notes = make('notes');
		await notes.show();
		expect(notes.shown).toEqual({ state: 'unreadable' });
		const lender = make('lender');
		await lender.show();
		expect(lender.shown).toEqual({ state: 'none' });
	});

	it('a rate limit is a failure with the seconds to wait, never a value', async () => {
		const limited = new ApiError({
			kind: 'retry',
			status: 429,
			code: 'too_many_requests',
			seconds: 2
		});
		const reveal = make('serial_number', () => Promise.reject(limited));
		await reveal.show();
		expect(reveal.shown).toEqual({ state: 'failed', failure: limited.failure });
	});
});
