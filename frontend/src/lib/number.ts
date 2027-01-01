import { getLocale } from './paraglide/runtime.js';

/*
 * Swiss formats (concept/architecture.md 6). Numbers and money look the same in both languages (`de-CH`: 1'234.50),
 * dates follow the language. No floating point: decimals are strings, money is whole Rappen.
 */
const NUMBERS = 'de-CH';
const DATES: Record<string, string> = { de: 'de-CH', en: 'en-GB' };

/** Spaces of all kinds and apostrophes only group digits. */
const GROUPING = /[\s'’]/g;

/**
 * A typed number as a decimal string ("1'234,50" is "1234.50"), or null when it is none. Comma and point both work, and
 * a single one is always the decimal separator, whatever follows. Only one that occurs several times, or before the
 * other one, groups thousands ("1.234,50").
 */
export function decimalText(typed: string): string | null {
	const text = typed.replace(GROUPING, '');
	// "42." is 42, so calculated values do not flicker while someone types.
	const single = /^(\d*)(?:[.,](\d*))?$/.exec(text);
	if (single) {
		if (!/\d/.test(text)) return null;
		return (single[1] || '0') + (single[2] ? `.${single[2]}` : '');
	}
	const grouped = /^[1-9]\d{0,2}(?:([.,])\d{3})(?:\1\d{3})*(?:(?!\1)[.,](\d+))?$/.exec(text);
	if (!grouped) return null;
	const [, separator, fraction] = grouped;
	const whole = (fraction === undefined ? text : text.slice(0, -fraction.length - 1)).replaceAll(
		separator,
		''
	);
	return fraction === undefined ? whole : `${whole}.${fraction}`;
}

/** A typed amount of money in whole Rappen ("12,5" is 1250), or null when it is none or has more than two decimals. */
export function rappenOf(typed: string): number | null {
	const parts = /^(\d+)(?:\.(\d{1,2}))?$/.exec(decimalText(typed) ?? '');
	if (!parts) return null;
	const rappen = Number(parts[1] + (parts[2] ?? '').padEnd(2, '0'));
	return Number.isSafeInteger(rappen) ? rappen : null;
}

/** A typed price per round in whole thousandths of a franc ("0,285" is 285), or null when it is none. */
export function millisOf(typed: string): number | null {
	const parts = /^(\d+)(?:\.(\d{1,3}))?$/.exec(decimalText(typed) ?? '');
	if (!parts) return null;
	const millis = Number(parts[1] + (parts[2] ?? '').padEnd(3, '0'));
	return Number.isSafeInteger(millis) ? millis : null;
}

/** Thousandths of a franc as a form field shows them ("0.285", read back by `millisOf`). */
export function millisText(millis: number): string {
	if (!Number.isSafeInteger(millis) || millis < 0)
		throw new RangeError(`not whole thousandths: ${millis}`);
	const digits = String(millis).padStart(4, '0');
	return `${digits.slice(0, -3)}.${digits.slice(-3)}`;
}

/** A price per round (thousandths of a franc) as "CHF 0.285". */
export const formatPerRound = (millis: number): string => `CHF\u00a0${formatMillis(millis)}`;

/** A whole number (rounds, boxes) for the screen: "1'000". */
export const formatCount = (count: number): string => formatNumber(String(count), 0);

/** Whether a text that is being typed has no decimal too many. */
export function fitsDecimals(text: string, decimals: number): boolean {
	return (/[.,](\d*)$/.exec(text)?.[1] ?? '').length <= decimals;
}

/**
 * A decimal string for the screen. With `decimals` it has exactly that many, rounded half away from zero; without, those
 * it is written with. Intl reads the string itself: no floating point on the way. Some ICU versions group with a
 * typographic apostrophe; the app always shows the plain one.
 */
export function formatNumber(value: string, decimals?: number): string {
	const digits = decimals ?? value.split('.')[1]?.length ?? 0;
	return new Intl.NumberFormat(NUMBERS, {
		minimumFractionDigits: digits,
		maximumFractionDigits: digits
	})
		.format(value as `${number}`)
		.replaceAll('’', "'");
}

/** Whole Rappen as a form field shows them for editing ("1234.50", read back by `rappenOf`); empty for none. */
export function rappenText(rappen: number | null | undefined): string {
	if (rappen == null) return '';
	if (!Number.isSafeInteger(rappen) || rappen < 0)
		throw new RangeError(`not whole Rappen: ${rappen}`);
	const digits = String(rappen).padStart(3, '0');
	return `${digits.slice(0, -2)}.${digits.slice(-2)}`;
}

/** Whole Rappen as "CHF 1'234.50", not broken between currency and amount. */
export const formatMoney = (rappen: number): string => `CHF\u00a0${formatAmount(rappen)}`;

/** Whole Rappen without the currency, where it is said once (a chart's scale): "1'234.50". */
export function formatAmount(rappen: number): string {
	if (!Number.isSafeInteger(rappen)) throw new RangeError(`not whole Rappen: ${rappen}`);
	const digits = String(Math.abs(rappen)).padStart(3, '0');
	const sign = rappen < 0 ? '-' : '';
	return formatNumber(`${sign}${digits.slice(0, -2)}.${digits.slice(-2)}`, 2);
}

/** A price per round (thousandths of a franc) without the currency: "0.285". */
export const formatMillis = (millis: number): string => formatNumber(millisText(millis), 3);

/** An ISO date (`YYYY-MM-DD`) for the screen: "26.12.2026" in German, "26 Dec 2026" in English. */
export function formatDate(value: string, language: string = getLocale()): string {
	return new Intl.DateTimeFormat(DATES[language] ?? DATES.de, {
		dateStyle: 'medium',
		timeZone: 'UTC'
	}).format(new Date(`${value}T00:00:00Z`));
}

/** The name of a month (1 to 12): "März", "March". */
export function formatMonth(month: number, language: string = getLocale()): string {
	return new Intl.DateTimeFormat(DATES[language] ?? DATES.de, {
		month: 'long',
		timeZone: 'UTC'
	}).format(new Date(Date.UTC(2000, month - 1, 1)));
}

/** A month of a year: "März 2026", "March 2026". */
export function formatYearMonth(
	year: number,
	month: number,
	language: string = getLocale()
): string {
	return new Intl.DateTimeFormat(DATES[language] ?? DATES.de, {
		month: 'long',
		year: 'numeric',
		timeZone: 'UTC'
	}).format(new Date(Date.UTC(year, month - 1, 1)));
}

/** A month (1 to 12) on a chart's axis: "Jan." or "Jan"; `narrow`: "J". */
export function formatMonthShort(
	month: number,
	narrow = false,
	language: string = getLocale()
): string {
	return new Intl.DateTimeFormat(DATES[language] ?? DATES.de, {
		month: narrow ? 'narrow' : 'short',
		timeZone: 'UTC'
	}).format(new Date(Date.UTC(2000, month - 1, 1)));
}

/**
 * An RFC 3339 timestamp from the server as a local day and time to the minute: "26.12.2026, 14:05" in German,
 * "26 Dec 2026, 14:05" in English.
 */
export function formatDateTime(timestamp: string, language: string = getLocale()): string {
	const at = new Date(timestamp);
	if (Number.isNaN(at.getTime())) throw new RangeError(`not a timestamp: ${timestamp}`);
	return new Intl.DateTimeFormat(DATES[language] ?? DATES.de, {
		dateStyle: 'medium',
		timeStyle: 'short'
	}).format(at);
}

/** The local calendar day (`YYYY-MM-DD`) of an RFC 3339 timestamp from the server, for `formatDate`. */
export function dayOf(timestamp: string): string {
	const at = new Date(timestamp);
	if (Number.isNaN(at.getTime())) throw new RangeError(`not a timestamp: ${timestamp}`);
	const pad = (n: number) => String(n).padStart(2, '0');
	return `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}`;
}

const DAY = 86_400_000;
const isoOf = (at: Date) => at.toISOString().slice(0, 10);

/**
 * A typed day as `YYYY-MM-DD`, or null when it is none: "26.12.", "26.12.26", "26.12.2026" (also with "/") or the ISO
 * form. Without a year it is the last such day up to `today`: sessions are written down after they happened.
 */
export function dateOf(typed: string, today: string): string | null {
	const text = typed.replace(/\s/g, '');
	const iso = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text);
	const short = /^(\d{1,2})[./](\d{1,2})(?:[./](\d{2}|\d{4})?)?$/.exec(text);
	if (!iso && !short) return null;
	const [day, month] = iso ? [+iso[3], +iso[2]] : [+short![1], +short![2]];
	const year = iso ? iso[1] : short![3];
	const on = (y: number) => {
		const at = new Date(Date.UTC(y, month - 1, day));
		return at.getUTCMonth() === month - 1 && at.getUTCDate() === day ? isoOf(at) : null;
	};
	if (year !== undefined) return on(year.length === 2 ? 2000 + Number(year) : Number(year));
	const now = Number(today.slice(0, 4));
	const here = on(now);
	return here !== null && here <= today ? here : on(now - 1);
}

/** A day as the desktop's date field shows it ("26.12.2026", read back by `dateOf`). */
export const dateText = (iso: string): string =>
	/^\d{4}-\d{2}-\d{2}$/.test(iso) ? iso.split('-').reverse().join('.') : iso;

/** The day `days` later (negative: earlier). */
export const addDays = (iso: string, days: number): string =>
	isoOf(new Date(Date.parse(`${iso}T00:00:00Z`) + days * DAY));
