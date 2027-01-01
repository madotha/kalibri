/*
 * The scale and the places of the charts of the statistics page (concept/data-model.md 7.6). The app draws them
 * itself as SVG: no chart library, nothing from another server, no style attribute (the Content-Security-Policy
 * forbids it); sizes are attributes of the SVG elements. The values are whole numbers (counts, Rappen, thousandths of
 * a franc); only the places on the screen are fractions of a pixel.
 */

/** The top of a scale: the smallest 1, 2 or 5 × 10^k at or above `max`, at least 1. */
export function niceMax(max: number): number {
	if (!Number.isSafeInteger(max)) throw new RangeError(`not a whole number: ${max}`);
	for (let power = 1; power <= Number.MAX_SAFE_INTEGER / 10; power *= 10) {
		for (const step of [1, 2, 5]) if (step * power >= max) return step * power;
	}
	return Number.MAX_SAFE_INTEGER;
}

/** The lines across a chart: the top, and its half when that is a whole number. */
export const gridLines = (top: number): number[] => (top % 2 === 0 ? [top / 2, top] : [top]);

/** The days since 1970 of a `YYYY-MM-DD` day: the time axis. */
export const dayNumber = (iso: string): number =>
	Math.round(Date.parse(`${iso}T00:00:00Z`) / 86_400_000);

/** Where `value` of a scale `0..top` lies on an axis of `length` pixels, from its start. */
export const along = (value: number, top: number, length: number): number =>
	top <= 0 ? 0 : (Math.min(Math.max(value, 0), top) / top) * length;

/** The x of each of `count` points in time (day numbers) on an axis of `length` pixels; one alone is in the middle. */
export function timeAxis(days: number[], length: number): number[] {
	if (days.length === 0) return [];
	const first = Math.min(...days);
	const span = Math.max(...days) - first;
	return days.map((day) => (span === 0 ? length / 2 : ((day - first) / span) * length));
}

/** A column of a bar chart: its place and width in a slot of `slot` pixels, a gap on each side. */
export const column = (index: number, slot: number): { x: number; width: number } => ({
	x: index * slot + (slot * 3) / 20,
	width: (slot * 14) / 20
});

/** The index of the largest value (the first of equal ones), or -1 when all are 0. */
export function peak(values: number[]): number {
	let best = -1;
	values.forEach((value, index) => {
		if (value > 0 && (best < 0 || value > values[best])) best = index;
	});
	return best;
}
