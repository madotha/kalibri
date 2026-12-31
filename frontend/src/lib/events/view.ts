import type { EventSummary, Lists, SettlementView } from '#lib/api/client.ts';
import { formatCount } from '#lib/number.ts';
import { m } from '#lib/paraglide/messages.js';
import type { Person } from './model.ts';

export const personName = (person: Person): string => (person.self ? m.ev_me() : person.name);

/** "Demo Marke Range 124 #61". */
export const boxLabel = (box: SettlementView['boxes'][number]): string =>
	`${box.manufacturer} ${box.product} #${box.box_no}`;

export const resultLabels = () => ({
	box: boxLabel,
	foreign: (name: string) => m.ev_foreign_line({ name }),
	preparation: m.ev_preparation()
});

export const copyLabels = () => ({
	shots: (name: string, count: number) => m.ev_copy_shots({ name, shots: formatCount(count) }),
	ammunition: m.ev_ammunition(),
	preparation: m.ev_copy_preparation(),
	total: m.ev_total()
});

/** What a list row says about the money of an event: "offen: 2 von 3", "alles bezahlt", or the status. */
export function paidText(event: Pick<EventSummary, 'status' | 'payers' | 'unpaid'>): string {
	if (event.status === 'draft') return m.ev_draft();
	const payers = event.payers ?? 0;
	const unpaid = event.unpaid ?? 0;
	if (payers === 0) return m.ev_final();
	return unpaid === 0
		? m.ev_all_paid()
		: m.ev_unpaid({ unpaid: formatCount(unpaid), payers: formatCount(payers) });
}

/** "Ort · Anlage", or empty. */
export function eventPlace(
	lists: Lists | null,
	event: { place_id?: string | null; facility_id?: string | null }
): string {
	const place = lists?.places.find((p) => p.id === event.place_id)?.name;
	const facility = lists?.facilities.find((f) => f.id === event.facility_id)?.name;
	return [place, facility].filter(Boolean).join(' · ');
}
