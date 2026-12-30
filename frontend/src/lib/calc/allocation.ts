/*
 * The browser's copy of the allocation rules (`backend/crates/calc/src/allocation.rs`, where they are described), for
 * the preview of the session form: which boxes a line takes its rounds from, what a line consumes, what the rounds
 * of a box cost by their place in its ledger. What the server books is what counts. Both run the vectors in
 * `testdata/calc/`. Counts are whole numbers up to MAX_COUNT, so plain numbers hold them exactly.
 */

import { CalcError, MAX_COUNT, costOfRounds } from './money.ts';

/** A box that can give rounds to the lines of a session. */
export interface StockBox {
	id: string;
	product: string;
	/** The purchase date, `YYYY-MM-DD`. */
	purchased: string;
	boxNo: number;
	size: number;
	/** What the box holds now, plus what this session took from it before. */
	available: number;
}

export interface LineDemand {
	product: string;
	/** The rounds that leave the stock (`consumed`). */
	rounds: number;
	/** [box, rounds] the user chose; they add up to `rounds`. Left out: the app chooses. */
	chosen?: readonly (readonly [string, number])[];
	/** The boxes the line took from when it was saved before, in that order. */
	previous?: readonly string[];
}

export interface LineAllocation {
	takes: [string, number][];
	unallocated: number;
}

const isCount = (n: number, min: number) => Number.isSafeInteger(n) && n >= min && n <= MAX_COUNT;

/**
 * What a line consumes: the typed number, else the shots plus the defective rounds; for reusable ammunition only the
 * defective ones. A typed number below the defective rounds is refused (`defective`).
 */
export function consumed(
	shots: number,
	defective: number,
	typed: number | null | undefined,
	reusable: boolean
): number {
	if (!isCount(shots, 0) || !isCount(defective, 0)) throw new CalcError('rounds');
	if (typed !== null && typed !== undefined) {
		if (!isCount(typed, 0)) throw new CalcError('rounds');
		if (typed < defective) throw new CalcError('defective');
		return typed;
	}
	if (reusable) return defective;
	if (shots + defective > MAX_COUNT) throw new CalcError('rounds');
	return shots + defective;
}

const compare = <T extends string | number>(a: T, b: T) => (a === b ? 0 : a < b ? -1 : 1);
const sealed = (left: number, size: number) => (left >= size ? 1 : 0);

/** Oldest first among the boxes `of` with rounds left: open before sealed, purchase date, number, ID. */
function oldestFirst(
	boxes: readonly StockBox[],
	left: readonly number[],
	of: readonly number[]
): number[] {
	return of
		.filter((i) => left[i] > 0)
		.sort((a, b) => {
			const x = boxes[a];
			const y = boxes[b];
			return (
				compare(sealed(left[a], x.size), sealed(left[b], y.size)) ||
				compare(x.purchased, y.purchased) ||
				compare(x.boxNo, y.boxNo) ||
				compare(x.id, y.id)
			);
		});
}

function check(boxes: readonly StockBox[], lines: readonly LineDemand[]) {
	for (const b of boxes) {
		if (!isCount(b.size, 1)) throw new CalcError('box_size');
		if (!Number.isSafeInteger(b.available) || b.available < 0 || b.available > b.size) {
			throw new CalcError('rounds');
		}
	}
	for (const line of lines) {
		if (!isCount(line.rounds, 0)) throw new CalcError('rounds');
		if (line.chosen === undefined) continue;
		let sum = 0;
		line.chosen.forEach(([key, rounds], index) => {
			if (!isCount(rounds, 1)) throw new CalcError('rounds');
			if (line.chosen?.slice(0, index).some(([other]) => other === key))
				throw new CalcError('chosen_twice');
			sum += rounds;
		});
		if (sum !== line.rounds) throw new CalcError('chosen_sum');
	}
}

/** The boxes of every line of a session: chosen lines first, then the others (their previous boxes, then oldest first). */
export function allocate(
	boxes: readonly StockBox[],
	lines: readonly LineDemand[]
): LineAllocation[] {
	check(boxes, lines);
	const left = boxes.map((b) => b.available);
	const result: (LineAllocation | undefined)[] = lines.map(() => undefined);
	const find = (key: string, product: string) =>
		boxes.findIndex((b) => b.id === key && b.product === product);
	lines.forEach((line, index) => {
		if (line.chosen === undefined) return;
		const takes: [string, number][] = [];
		let unallocated = 0;
		for (const [key, rounds] of line.chosen) {
			const i = find(key, line.product);
			const take = i < 0 ? 0 : rounds < left[i] ? rounds : left[i];
			if (i >= 0) left[i] -= take;
			if (take > 0) takes.push([key, take]);
			unallocated += rounds - take;
		}
		result[index] = { takes, unallocated };
	});
	lines.forEach((line, index) => {
		if (line.chosen !== undefined) return;
		const sequence: number[] = [];
		for (const key of line.previous ?? []) {
			const i = find(key, line.product);
			if (i >= 0 && !sequence.includes(i)) sequence.push(i);
		}
		const rest = boxes
			.map((_, i) => i)
			.filter((i) => boxes[i].product === line.product && !sequence.includes(i));
		sequence.push(...oldestFirst(boxes, left, rest));
		let need = line.rounds;
		const takes: [string, number][] = [];
		for (const i of sequence) {
			if (need === 0) break;
			const take = need < left[i] ? need : left[i];
			if (take > 0) {
				left[i] -= take;
				need -= take;
				takes.push([boxes[i].id, take]);
			}
		}
		result[index] = { takes, unallocated: need };
	});
	return result.filter((r): r is LineAllocation => r !== undefined);
}

/** For the hint "#61 ist älter": an older box of the same product with rounds that is not chosen; never blocks. */
export function olderBox(
	boxes: readonly StockBox[],
	chosen: readonly string[],
	boxId: string
): string | null {
	const at = boxes.findIndex((b) => b.id === boxId);
	if (at < 0) return null;
	const left = boxes.map((b, i) => (i === at && b.available < 1 ? 1 : b.available));
	const same = boxes.map((_, i) => i).filter((i) => boxes[i].product === boxes[at].product);
	for (const i of oldestFirst(boxes, left, same)) {
		if (i === at) return null;
		if (!chosen.includes(boxes[i].id)) return boxes[i].id;
	}
	return null;
}

/** The cost of each movement of a box by its place in the ledger (signed rounds, ledger order); rounds put back cost 0. */
export function ledgerCosts(price: number, size: number, rounds: readonly number[]): number[] {
	costOfRounds(price, size, 0, 0);
	let used = 0;
	return rounds.map((moved) => {
		if (!Number.isSafeInteger(moved) || moved < -size || moved > size)
			throw new CalcError('rounds');
		let cost = 0;
		if (moved < 0) {
			const n = -moved;
			const before = used < 0 ? 0 : used > size - n ? size - n : used;
			cost = costOfRounds(price, size, before, n);
		}
		used -= moved;
		return cost;
	});
}
