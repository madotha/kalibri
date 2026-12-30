/*
 * The browser's copy of the `calc` crate (`backend/crates/calc/src/money.rs`, where the rules are described), for
 * live previews; what the server calculates is what is stored. Both run the vectors in `testdata/calc/`.
 *
 * Money is whole Rappen, a price per round whole thousandths of a franc. Products are made in BigInt. ESLint refuses
 * floating point in this folder (eslint.config.js): `/` is only in `quotient`, `Number()` only in `result`.
 */

/** The largest amount: the last whole number that `number` counts exactly. */
export const MAX_RAPPEN = Number.MAX_SAFE_INTEGER;
/** The largest count of rounds or shots, and the largest weight: that of an `integer` column. */
export const MAX_COUNT = 2147483647;

export type CalcErrorCode =
	| 'amount'
	| 'box_size'
	| 'rounds'
	| 'weight'
	| 'no_weight'
	| 'chosen_sum'
	| 'chosen_twice'
	| 'defective'
	| 'reference';

export class CalcError extends RangeError {
	readonly code: CalcErrorCode;

	constructor(code: CalcErrorCode) {
		super(code);
		this.code = code;
	}
}

/** `value` as BigInt, when it is a whole number from `min` to `max`. */
function whole(value: number, min: number, max: number, code: CalcErrorCode): bigint {
	if (!Number.isSafeInteger(value) || value < min || value > max) throw new CalcError(code);
	return BigInt(value);
}

export const amount = (value: number) => whole(value, 0, MAX_RAPPEN, 'amount');
const boxSize = (value: number) => whole(value, 1, MAX_COUNT, 'box_size');

export function result(value: bigint): number {
	if (value > BigInt(MAX_RAPPEN)) throw new CalcError('amount');
	return Number(value);
}

/** Integer division of two values that are not negative. */
function quotient(numerator: bigint, denominator: bigint): bigint {
	return numerator / denominator;
}

export const roundHalfUp = (numerator: bigint, denominator: bigint) =>
	quotient(2n * numerator + denominator, 2n * denominator);

/** The cost of `rounds` rounds of a box, after `before` rounds of it have been counted already. */
export function costOfRounds(price: number, size: number, before: number, rounds: number): number {
	const p = amount(price);
	const s = boxSize(size);
	const b = whole(before, 0, size, 'rounds');
	const n = whole(rounds, 0, size - before, 'rounds');
	return result(roundHalfUp(p * (b + n), s) - roundHalfUp(p * b, s));
}

/** The box price from a typed price per round (thousandths of a franc), rounded to whole Rappen. */
export function boxPrice(perRound: number, size: number): number {
	return result(roundHalfUp(amount(perRound) * boxSize(size), 10n));
}

/** The price per round of a box in thousandths of a franc, for the screen. */
export function pricePerRound(price: number, size: number): number {
	return result(roundHalfUp(amount(price) * 10n, boxSize(size)));
}

/**
 * Splits `total` by whole-number weights (largest remainder, ties to the earlier part). The shares add up to
 * `total`; weights that add up to 0 are an error.
 */
export function split(total: number, weights: readonly number[]): number[] {
	const all = amount(total);
	const parts = weights.map((weight) => whole(weight, 0, MAX_COUNT, 'weight'));
	const sum = parts.reduce((a, b) => a + b, 0n);
	if (sum === 0n) throw new CalcError('no_weight');
	const shares = parts.map((weight) => quotient(all * weight, sum));
	const remainders = parts.map((weight) => (all * weight) % sum);
	const left = shares.reduce((rest, share) => rest - share, all);
	// Largest remainder first; the sort is stable, so equal remainders keep their order.
	const order = parts
		.map((_, index) => index)
		.sort((a, b) => (remainders[a] === remainders[b] ? 0 : remainders[a] < remainders[b] ? 1 : -1));
	for (const index of order.slice(0, result(left))) shares[index] += 1n;
	return shares.map(result);
}

/** The sum of amounts (a value total of the inventory); every amount and the sum are 0 to `MAX_RAPPEN`. */
export function total(amounts: readonly number[]): number {
	let sum = 0n;
	for (const value of amounts) {
		sum += amount(value);
		if (sum > BigInt(MAX_RAPPEN)) throw new CalcError('amount');
	}
	return result(sum);
}
