/*
 * The browser's copy of the settlement (`backend/crates/calc/src/settlement.rs`, where the rules are described), for
 * the live preview of an event; what the server calculates is what is stored. Both run
 * `testdata/calc/settlement.json`, whose events and results have the shapes of the types below.
 *
 * Participants and boxes are named by their place in the event's lists. Products and sums are made in BigInt
 * (money.ts).
 */

import {
	amount,
	CalcError,
	costOfRounds,
	MAX_COUNT,
	result,
	roundHalfUp,
	split,
	total
} from './money.ts';

export interface SettlementBox {
	/** The box price in Rappen; `null`: no price (it costs 0 and is flagged). */
	price: number | null;
	/** Rounds in the full box. */
	size: number;
}

/** A line of a session of the event: from boxes of the stock (`takes`), or foreign ammunition. */
export type ShotLine = {
	participant: number;
	/** The shots, the weight of a split by shots; defective rounds are not among them. */
	shots: number;
} & (
	| {
			/** [place in `boxes`, rounds] as booked; the rounds include the defective ones. */
			takes: [number, number][];
	  }
	| { foreign: true; price: number | null }
);

export type CostLine = { section: 'service' | 'other' } & (
	| { split: 'by_shots'; quantity: number; unitPrice: number }
	| { split: 'equal'; quantity: number; unitPrice: number; included: boolean[] }
	| { split: 'direct'; amounts: number[] }
);

export interface SettlementEvent {
	participants: number;
	/** The user's place among the participants. */
	self: number;
	/** "Mich einbeziehen": whether the user's shots count when the preparation is split. */
	includeSelf: boolean;
	boxes: SettlementBox[];
	lines: ShotLine[];
	/** The amount of each weapon of the inventory used at the event. */
	prepRates: number[];
	costLines: CostLine[];
}

export interface Shares {
	total: number;
	shares: number[];
	/** The sum of the shares minus the total: 0, unless the line has an error. */
	checksum: number;
	/** Why the line could not be split; its shares are then 0. */
	error?: CalcError['code'];
}

export interface Sum {
	total: number;
	shares: number[];
}

export interface Settlement {
	shots: number[];
	boxes: (Shares & { rounds: number[]; withoutPrice: boolean })[];
	/** The lines of foreign ammunition, with their place in `lines`. */
	foreign: (Shares & { line: number })[];
	preparation: Shares | null;
	costLines: Shares[];
	subtotals: { ammunition: Sum; preparation: Sum; services: Sum; other: Sum };
	total: Sum;
	checksum: number;
	complete: boolean;
}

/** The total of a cost line: quantity (thousandths) × unit price, to the nearest Rappen, a half upwards. */
export function lineTotal(quantity: number, unitPrice: number): number {
	return result(roundHalfUp(amount(quantity) * amount(unitPrice), 1000n));
}

const place = (value: number, length: number) =>
	Number.isSafeInteger(value) && value >= 0 && value < length;
const count = (value: number, min: number) =>
	Number.isSafeInteger(value) && value >= min && value <= MAX_COUNT;

function line(lineTotal: number, shares: number[], error?: CalcError['code']): Shares {
	const sum = shares.reduce((all, share) => all + BigInt(share), 0n);
	const checksum = result(sum - BigInt(lineTotal));
	return error === undefined
		? { total: lineTotal, shares, checksum }
		: { total: lineTotal, shares, checksum, error };
}

/** `amount` split by `weights`; weights that add up to 0 make a line with that error. */
function byWeights(amountToSplit: number, weights: number[]): Shares {
	try {
		return line(amountToSplit, split(amountToSplit, weights));
	} catch (error) {
		if (error instanceof CalcError && error.code === 'no_weight')
			return line(
				amountToSplit,
				weights.map(() => 0),
				'no_weight'
			);
		throw error;
	}
}

function sum(rows: readonly Sum[], participants: number): Sum {
	return {
		total: total(rows.map((row) => row.total)),
		shares: Array.from({ length: participants }, (_, p) => total(rows.map((row) => row.shares[p])))
	};
}

function checked(event: SettlementEvent) {
	const n = event.participants;
	if (!count(n, 1) || !place(event.self, n)) throw new CalcError('reference');
	for (const box of event.boxes) {
		if (!count(box.size, 1)) throw new CalcError('box_size');
		if (box.price !== null) amount(box.price);
	}
	for (const l of event.lines) {
		if (!place(l.participant, n)) throw new CalcError('reference');
		if (!count(l.shots, 0)) throw new CalcError('rounds');
		if ('takes' in l) {
			for (const [at, rounds] of l.takes) {
				if (!place(at, event.boxes.length)) throw new CalcError('reference');
				if (!count(rounds, 1)) throw new CalcError('rounds');
			}
		} else if (l.price !== null) amount(l.price);
	}
	for (const c of event.costLines) {
		if (c.split === 'equal' && c.included.length !== n) throw new CalcError('reference');
		if (c.split === 'direct' && c.amounts.length !== n) throw new CalcError('reference');
	}
}

/** The settlement of an event (data-model 7.3); see `settle` in the server's copy for the rules. */
export function settle(event: SettlementEvent): Settlement {
	checked(event);
	const n = event.participants;
	const zeros = () => Array.from({ length: n }, () => 0);

	const shots = zeros();
	for (const l of event.lines) {
		shots[l.participant] += l.shots;
		if (shots[l.participant] > MAX_COUNT) throw new CalcError('rounds');
	}

	const rounds = event.boxes.map(zeros);
	const taken = event.boxes.map(() => 0);
	const foreign: Settlement['foreign'] = [];
	event.lines.forEach((l, index) => {
		if ('takes' in l) {
			for (const [at, r] of l.takes) {
				taken[at] += r;
				if (taken[at] > event.boxes[at].size) throw new CalcError('rounds');
				rounds[at][l.participant] += r;
			}
		} else {
			const price = l.price ?? 0;
			const shares = zeros();
			shares[l.participant] = price;
			foreign.push({ line: index, ...line(price, shares) });
		}
	});
	const boxes = event.boxes.map((box, at) => {
		let shares: Shares;
		if (taken[at] === 0) shares = line(0, zeros());
		else {
			const cost = box.price === null ? 0 : costOfRounds(box.price, box.size, 0, taken[at]);
			shares = byWeights(cost, rounds[at]);
		}
		return { rounds: rounds[at], withoutPrice: box.price === null && taken[at] > 0, ...shares };
	});

	let preparation: Shares | null = null;
	if (event.prepRates.length > 0) {
		const weights = [...shots];
		if (!event.includeSelf) weights[event.self] = 0;
		preparation = byWeights(total(event.prepRates), weights);
	}

	const costLines = event.costLines.map((c): Shares => {
		if (c.split === 'direct') return line(total(c.amounts), [...c.amounts]);
		const lineAmount = lineTotal(c.quantity, c.unitPrice);
		return byWeights(
			lineAmount,
			c.split === 'by_shots' ? shots : c.included.map((t) => (t ? 1 : 0))
		);
	});

	const ammunitionLines: Shares[] = [...boxes, ...foreign];
	const inSection = (section: CostLine['section']) =>
		costLines.filter((_, index) => event.costLines[index].section === section);
	const subtotals = {
		ammunition: sum(ammunitionLines, n),
		preparation: sum(preparation === null ? [] : [preparation], n),
		services: sum(inSection('service'), n),
		other: sum(inSection('other'), n)
	};
	const all = sum(
		[subtotals.ammunition, subtotals.preparation, subtotals.services, subtotals.other],
		n
	);
	const lines = [...ammunitionLines, ...(preparation === null ? [] : [preparation]), ...costLines];
	return {
		shots,
		boxes,
		foreign,
		preparation,
		costLines,
		subtotals,
		total: all,
		checksum: line(all.total, all.shares).checksum,
		complete: lines.every((l) => l.error === undefined)
	};
}
