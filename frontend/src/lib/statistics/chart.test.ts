import { describe, expect, it } from 'vitest';
import { along, column, dayNumber, gridLines, niceMax, peak, timeAxis } from './chart.ts';

describe('the scale of a chart', () => {
	it('tops at 1, 2 or 5 times a power of ten', () => {
		const cases: [number, number][] = [
			[0, 1],
			[1, 1],
			[2, 2],
			[3, 5],
			[5, 5],
			[6, 10],
			[11, 20],
			[48, 50],
			[51, 100],
			[160, 200],
			[1_600, 2_000],
			[250, 500],
			[Number.MAX_SAFE_INTEGER, Number.MAX_SAFE_INTEGER]
		];
		for (const [max, top] of cases) expect(niceMax(max), String(max)).toBe(top);
		expect(() => niceMax(1.5)).toThrow(RangeError);
	});

	it('draws the half only where it is a whole number', () => {
		expect(gridLines(1)).toEqual([1]);
		expect(gridLines(5)).toEqual([5]);
		expect(gridLines(2)).toEqual([1, 2]);
		expect(gridLines(200)).toEqual([100, 200]);
	});

	it('places a value on the axis, within the scale', () => {
		expect(along(50, 200, 100)).toBe(25);
		expect(along(0, 200, 100)).toBe(0);
		expect(along(300, 200, 100)).toBe(100);
		expect(along(-1, 200, 100)).toBe(0);
		expect(along(5, 0, 100)).toBe(0);
	});
});

describe('the time axis', () => {
	it('counts days, not hours', () => {
		expect(dayNumber('1970-01-02')).toBe(1);
		expect(dayNumber('2026-03-29') - dayNumber('2026-03-28')).toBe(1);
	});

	it('spreads the points by their days; one alone is in the middle', () => {
		const days = ['2026-01-10', '2026-01-20', '2026-02-09'].map(dayNumber);
		expect(timeAxis(days, 300)).toEqual([0, 100, 300]);
		expect(timeAxis([dayNumber('2026-01-10')], 300)).toEqual([150]);
		expect(timeAxis([], 300)).toEqual([]);
	});
});

describe('a bar chart', () => {
	it('leaves a gap on each side of a column', () => {
		expect(column(0, 20)).toEqual({ x: 3, width: 14 });
		expect(column(2, 20)).toEqual({ x: 43, width: 14 });
	});

	it('finds the largest value, the first of equal ones', () => {
		expect(peak([0, 3, 7, 7, 1])).toBe(2);
		expect(peak([0, 0])).toBe(-1);
		expect(peak([])).toBe(-1);
	});
});
