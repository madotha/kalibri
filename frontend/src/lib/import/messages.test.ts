import { describe, expect, it } from 'vitest';
import { formatDate, formatNumber } from '../number.ts';
import { planMessages, shownValue } from './messages.ts';

describe('the preview values', () => {
	it('writes unambiguous dates and amounts as the app does, else as in the file', () => {
		expect(shownValue('purchase_date', '2019-04-12')).toBe(formatDate('2019-04-12'));
		expect(shownValue('paid_price', '1850')).toBe(formatNumber('1850', 2));
		expect(shownValue('purchase_date', '12.04.2019')).toBe('12.04.2019');
		expect(shownValue('paid_price', "1'850.00")).toBe("1'850.00");
		expect(shownValue('paid_price', '-')).toBe('-');
		expect(shownValue('model', '2019-04-12')).toBe('2019-04-12');
	});
});

describe('the codes of the plan', () => {
	it('says each rejected member once', () => {
		const said = planMessages([
			{ field: 'boxes[0]', code: 'invalid' },
			{ field: 'boxes[1]', code: 'invalid' }
		]);
		expect(said).toBe(planMessages([{ field: 'boxes[2]', code: 'twice' }]));
		expect(planMessages([{ field: 'file', code: 'too_many_rows' }])).toContain('20’000');
	});
});
