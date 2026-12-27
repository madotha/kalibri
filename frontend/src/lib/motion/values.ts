/** The --motion-* values of app.css, for the parts that move by code. */
const value = (name: string): string =>
	getComputedStyle(document.documentElement).getPropertyValue(`--motion-${name}`).trim();

/** A plain number, e.g. a way in px. */
export const amount = (name: string): number => Number.parseFloat(value(name)) || 0;

/** A time in ms, written "600ms" or "0.6s". */
export function time(name: string): number {
	const written = value(name);
	return amount(name) * (written.endsWith('ms') ? 1 : 1000);
}
