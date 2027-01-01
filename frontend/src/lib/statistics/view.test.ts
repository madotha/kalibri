import { describe, expect, it } from 'vitest';
import { m } from '#lib/paraglide/messages.js';
import { isShort, reachText } from './view.ts';

describe('the reach of a calibre', () => {
	it('says months, then years, and what has no pace', () => {
		const cases: [number, number | null, string][] = [
			[0, 0, m.stats_reach_empty()],
			[0, null, m.stats_reach_empty()],
			[500, null, m.stats_reach_no_pace()],
			[20, 0, m.stats_reach_under_month()],
			[50, 1, m.stats_reach_month()],
			[250, 5, m.stats_reach_months({ count: '5' })],
			[999, 23, m.stats_reach_months({ count: '23' })],
			[999, 24, m.stats_reach_years({ count: '2' })],
			[4000, 48, m.stats_reach_years({ count: '4' })],
			[9999, 59, m.stats_reach_years({ count: '4' })],
			[99_999, 12_000, m.stats_reach_years({ count: "1'000" })]
		];
		for (const [rounds, months, text] of cases)
			expect(reachText({ rounds, months }), `${rounds}, ${months}`).toBe(text);
	});

	it('is short below three months, or when nothing is left', () => {
		expect(isShort({ rounds: 0, months: null })).toBe(true);
		expect(isShort({ rounds: 20, months: 2 })).toBe(true);
		expect(isShort({ rounds: 200, months: 3 })).toBe(false);
		expect(isShort({ rounds: 200, months: null })).toBe(false);
	});
});
