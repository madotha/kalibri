import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { boxPrice, CalcError, costOfRounds, pricePerRound, split, total } from './money.ts';

// The same files as the server's tests (backend/crates/calc/tests/vectors.rs).
type Vector = Record<string, unknown> & { name: string; error?: string };

function vectors(name: string): Vector[] {
	const file = new URL(`../../../../testdata/calc/${name}.json`, import.meta.url);
	return JSON.parse(readFileSync(file, 'utf8')) as Vector[];
}

function check(vector: Vector, call: () => unknown, expected: unknown) {
	if (vector.error === undefined) {
		expect(call()).toEqual(expected);
	} else {
		expect(call).toThrow(new CalcError(vector.error as CalcError['code']));
	}
}

const n = (value: unknown) => value as number;

describe('the shared vectors', () => {
	it.each(vectors('cost'))('cost: $name', (v) => {
		check(v, () => costOfRounds(n(v.price), n(v.size), n(v.before), n(v.rounds)), v.cost);
	});
	it.each(vectors('box-price'))('box price: $name', (v) => {
		check(v, () => boxPrice(n(v.perRound), n(v.size)), v.price);
	});
	it.each(vectors('price-per-round'))('price per round: $name', (v) => {
		check(v, () => pricePerRound(n(v.price), n(v.size)), v.perRound);
	});
	it.each(vectors('split'))('split: $name', (v) => {
		check(v, () => split(n(v.total), v.weights as number[]), v.shares);
	});
	it.each(vectors('total'))('total: $name', (v) => {
		check(v, () => total(v.amounts as number[]), v.total);
	});
});

// Only here: the server's types cannot hold these.
it('refuses numbers that are not whole', () => {
	expect(() => costOfRounds(10.5, 50, 0, 1)).toThrow(new CalcError('amount'));
	expect(() => costOfRounds(100, 50, 0, 1.5)).toThrow(new CalcError('rounds'));
	expect(() => boxPrice(Number.NaN, 50)).toThrow(new CalcError('amount'));
	expect(() => split(100, [0.5])).toThrow(new CalcError('weight'));
});
