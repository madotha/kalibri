import type { CalibreReach } from '#lib/api/client.ts';
import { formatCount } from '#lib/number.ts';
import { m } from '#lib/paraglide/messages.js';

/** From this many months on, the reach is said in whole years. */
const IN_YEARS = 24;

/**
 * How long the rounds of a calibre last at the pace of the last 12 months (concept/data-model.md 7.6): "aufgebraucht",
 * "weniger als 1 Monat", "1 Monat", "5 Monate", "über 4 Jahre", or no pace when nothing was consumed.
 */
export function reachText(reach: Pick<CalibreReach, 'rounds' | 'months'>): string {
	if (reach.rounds === 0) return m.stats_reach_empty();
	if (reach.months === null || reach.months === undefined) return m.stats_reach_no_pace();
	if (reach.months === 0) return m.stats_reach_under_month();
	if (reach.months === 1) return m.stats_reach_month();
	if (reach.months < IN_YEARS) return m.stats_reach_months({ count: formatCount(reach.months) });
	return m.stats_reach_years({ count: formatCount(Math.floor(reach.months / 12)) });
}

/** Reach below this many months is marked as short. */
export const SHORT_REACH = 3;

export const isShort = (reach: Pick<CalibreReach, 'rounds' | 'months'>): boolean =>
	reach.rounds === 0 || (reach.months != null && reach.months < SHORT_REACH);
