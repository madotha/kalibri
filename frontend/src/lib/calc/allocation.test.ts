import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
	allocate,
	consumed,
	ledgerCosts,
	olderBox,
	type LineDemand,
	type StockBox
} from './allocation.ts';
import { CalcError } from './money.ts';

// The same files as the server's tests (backend/crates/calc/tests/vectors.rs).
type Vector = Record<string, unknown> & { name: string; error?: string };

function vectors(name: string): Vector[] {
	const file = new URL(`../../../../testdata/calc/${name}.json`, import.meta.url);
	return JSON.parse(readFileSync(file, 'utf8')) as Vector[];
}

function check(vector: Vector, call: () => unknown, expected: () => unknown) {
	if (vector.error === undefined) {
		expect(call()).toEqual(expected());
	} else {
		expect(call).toThrow(new CalcError(vector.error as CalcError['code']));
	}
}

type VectorLine = Omit<LineDemand, 'rounds'> & {
	rounds?: number;
	shots?: number;
	defective?: number;
	consumed?: number;
	reusable?: boolean;
};

const demand = (line: VectorLine): LineDemand => ({
	product: line.product,
	rounds:
		line.shots === undefined
			? (line.rounds ?? 0)
			: consumed(line.shots, line.defective ?? 0, line.consumed, line.reusable ?? false),
	chosen: line.chosen,
	previous: line.previous
});

describe('the shared vectors', () => {
	it.each(vectors('allocation'))('allocation: $name', (v) => {
		check(
			v,
			() => allocate(v.boxes as StockBox[], (v.lines as VectorLine[]).map(demand)),
			() => v.result
		);
	});
	it.each(vectors('consumed'))('consumed: $name', (v) => {
		check(
			v,
			() =>
				consumed(
					v.shots as number,
					v.defective as number,
					v.typed as number | null,
					v.reusable as boolean
				),
			() => v.consumed
		);
	});
	it.each(vectors('ledger-cost'))('ledger cost: $name', (v) => {
		check(
			v,
			() => ledgerCosts(v.price as number, v.size as number, v.rounds as number[]),
			() => v.costs
		);
	});
	it.each(vectors('older-box'))('older box: $name', (v) => {
		expect(olderBox(v.boxes as StockBox[], v.chosen as string[], v.box as string)).toEqual(v.older);
	});
});

// Only here: the server's types cannot hold these.
it('refuses counts that are not whole', () => {
	expect(() => consumed(1.5, 0, null, false)).toThrow(new CalcError('rounds'));
	expect(() => consumed(1, 0.5, null, false)).toThrow(new CalcError('rounds'));
	expect(() => allocate([], [{ product: 'p', rounds: 0.5 }])).toThrow(new CalcError('rounds'));
	expect(() => ledgerCosts(100, 50, [-0.5])).toThrow(new CalcError('rounds'));
});
