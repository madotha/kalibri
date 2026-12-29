import { describe, expect, it } from 'vitest';
import {
	dayOf,
	decimalText,
	fitsDecimals,
	formatDate,
	formatMoney,
	formatNumber,
	rappenOf,
	rappenText
} from './number.ts';

describe('rappenText', () => {
	it.each([
		[null, ''],
		[0, '0.00'],
		[5, '0.05'],
		[85000, '850.00'],
		[123456789, '1234567.89']
	])('%s is %s, and reads back', (rappen, text) => {
		expect(rappenText(rappen)).toBe(text);
		if (rappen !== null) expect(rappenOf(text)).toBe(rappen);
	});

	it('refuses what is no whole, positive amount', () => {
		expect(() => rappenText(-1)).toThrow(RangeError);
		expect(() => rappenText(1.5)).toThrow(RangeError);
	});
});

describe('decimalText', () => {
	it.each([
		['55', '55'],
		['55,5', '55.5'],
		[' 0,50 ', '0.50'],
		[',5', '0.5'],
		['42.', '42'],
		['1.234', '1.234'],
		["1'234.50", '1234.50'],
		["1'234,50", '1234.50'],
		['1’234.50', '1234.50'],
		['1 234,50', '1234.50'],
		['1.234,50', '1234.50'],
		['1,234.50', '1234.50'],
		['1.234.567', '1234567']
	])('%s is %s', (typed, expected) => {
		expect(decimalText(typed)).toBe(expected);
	});

	it.each(['', '.', 'abc', '-5', '1e3', '4 l', '1,2,3', '12.34,5', '1,2.3.4', '1.234,567.8'])(
		'%s is no number',
		(typed) => {
			expect(decimalText(typed)).toBeNull();
		}
	);
});

describe('money', () => {
	it('reads comma and point as whole Rappen', () => {
		expect(rappenOf("1'234.50")).toBe(123450);
		expect(rappenOf('1234,5')).toBe(123450);
		expect(rappenOf('0,05')).toBe(5);
		// 0.29 * 100 is not 29 in floating point.
		expect(rappenOf('0.29')).toBe(29);
		for (const none of ['', '-1', '1.234', '99999999999999999'])
			expect(rappenOf(none), none).toBeNull();
	});

	it('shows two decimals and a plain apostrophe', () => {
		expect(formatMoney(123450)).toBe("CHF\u00a01'234.50");
		expect(formatMoney(5)).toBe('CHF\u00a00.05');
		expect(formatMoney(-1250)).toBe('CHF\u00a0-12.50');
		expect(formatMoney(0)).toBe('CHF\u00a00.00');
		expect(() => formatMoney(1.5)).toThrow(RangeError);
	});
});

describe('formatNumber', () => {
	it('groups the Swiss way and keeps or rounds the decimals', () => {
		expect(formatNumber('1234.50')).toBe("1'234.50");
		expect(formatNumber('12345')).toBe("12'345");
		expect(formatNumber('0.4125', 3)).toBe('0.413');
		expect(formatNumber('7', 2)).toBe('7.00');
	});
});

describe('fitsDecimals', () => {
	it('refuses a decimal too many', () => {
		for (const text of ['12', '12.', '12,50']) expect(fitsDecimals(text, 2), text).toBe(true);
		expect(fitsDecimals('12.505', 2)).toBe(false);
	});
});

describe('formatDate', () => {
	it('follows the language and shows the day as it is', () => {
		expect(formatDate('2026-12-26', 'de')).toBe('26.12.2026');
		expect(formatDate('2026-12-26', 'en')).toBe('26 Dec 2026');
		expect(formatDate('2028-02-29', 'de')).toBe('29.02.2028');
		// The default is the language of the texts, German where nothing is chosen.
		expect(formatDate('2027-01-01')).toMatch(/^(01\.01\.2027|1 Jan 2027)$/);
	});
});

describe('dayOf', () => {
	it('takes the local day of a server timestamp', () => {
		const at = new Date(2026, 11, 26, 23, 30);
		expect(dayOf(at.toISOString())).toBe('2026-12-26');
		expect(() => dayOf('yesterday')).toThrow(RangeError);
	});
});
