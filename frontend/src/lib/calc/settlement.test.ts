import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { CalcError } from './money.ts';
import { lineTotal, settle, type SettlementEvent } from './settlement.ts';

// The same file as the server's tests (backend/crates/calc/tests/vectors.rs).
type Vector = SettlementEvent & { name: string; error?: CalcError['code']; result?: unknown };

const file = new URL('../../../../testdata/calc/settlement.json', import.meta.url);
const vectors = JSON.parse(readFileSync(file, 'utf8')) as Vector[];

describe('the shared vectors', () => {
	it.each(vectors)('settlement: $name', (v) => {
		if (v.error === undefined) expect(settle(v)).toEqual(v.result);
		else expect(() => settle(v)).toThrow(new CalcError(v.error));
	});
});

// Only here: the server's types cannot hold these.
it('refuses numbers that are not whole', () => {
	const event: SettlementEvent = {
		participants: 2,
		self: 0,
		includeSelf: true,
		boxes: [],
		lines: [],
		prepRates: [],
		costLines: []
	};
	expect(() => settle({ ...event, participants: 1.5 })).toThrow(new CalcError('reference'));
	expect(() => settle({ ...event, self: 0.5 })).toThrow(new CalcError('reference'));
	expect(() =>
		settle({ ...event, lines: [{ participant: 0, shots: 1.5, foreign: true, price: null }] })
	).toThrow(new CalcError('rounds'));
	expect(() => lineTotal(1500.5, 100)).toThrow(new CalcError('amount'));
});
