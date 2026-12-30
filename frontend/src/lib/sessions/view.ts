import type { Lists, SessionSummary } from '#lib/api/client.ts';
import { formatCount, formatDate } from '#lib/number.ts';
import { m } from '#lib/paraglide/messages.js';

/** "Ort · Anlage", or empty. */
export function placeName(
	lists: Lists | null,
	session: Pick<SessionSummary, 'place_id' | 'facility_id'>
): string {
	const place = lists?.places.find((p) => p.id === session.place_id)?.name;
	const facility = lists?.facilities.find((f) => f.id === session.facility_id)?.name;
	return [place, facility].filter(Boolean).join(' · ');
}

/** "12.12.2026 · Ort". */
export const sessionName = (lists: Lists | null, session: SessionSummary): string =>
	[formatDate(session.date), placeName(lists, session)].filter(Boolean).join(' · ');

/** "1 Zeile", "3 Zeilen". */
export const lineCount = (count: number): string =>
	count === 1 ? m.ses_lines_one() : m.ses_lines({ count: formatCount(count) });
