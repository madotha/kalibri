import type {
	Category,
	Facility,
	ListEntry,
	ListName,
	Lists,
	Subcategory
} from '#lib/api/client.ts';
import { m } from '#lib/paraglide/messages.js';

/**
 * The six lists of the settings page; subcategories are shown under their category, facilities under their place.
 */
export type Section = 'items' | 'ammo' | 'manufacturers' | 'vendors' | 'calibres' | 'places';

export const sectionLabel = (section: Section): string =>
	({
		items: m.lists_item_categories,
		ammo: m.lists_ammo_categories,
		manufacturers: m.lists_manufacturers,
		vendors: m.lists_vendors,
		calibres: m.lists_calibres,
		places: m.lists_places
	})[section]();

export const listOf = (section: Section): ListName =>
	section === 'items' || section === 'ammo' ? 'categories' : section;

export function entriesOf(lists: Lists, section: Section): ListEntry[] {
	switch (section) {
		case 'items':
		case 'ammo':
			return lists.categories.filter((c) => c.scope === (section === 'items' ? 'item' : 'ammo'));
		default:
			return lists[section];
	}
}

/** What a picker offers of places or facilities: the visible ones, and a hidden one only while it is picked. */
export function pickable<T extends { id: string; name: string; hidden: boolean }>(
	entries: T[],
	selected: string | null
): { id: string; label: string }[] {
	return entries
		.filter((entry) => !entry.hidden || entry.id === selected)
		.map((entry) => ({ id: entry.id, label: entry.name }));
}

/** The facilities of one place; none while no place is picked. */
export const facilitiesOf = (facilities: Facility[], place: string | null): Facility[] =>
	facilities.filter((facility) => facility.place_id === place);

/**
 * What an entry may be merged into: the same list, and for categories, subcategories and facilities what belongs
 * together.
 */
export function mergeTargets(lists: Lists, list: ListName, entry: ListEntry): ListEntry[] {
	const others = (lists[list] as ListEntry[]).filter((other) => other.id !== entry.id);
	if (list === 'categories') {
		const { scope, kind } = entry as Category;
		return (others as Category[]).filter((c) => c.scope === scope && c.kind === kind);
	}
	if (list === 'subcategories') {
		const { category_id } = entry as Subcategory;
		return (others as Subcategory[]).filter((s) => s.category_id === category_id);
	}
	if (list === 'facilities') {
		const { place_id } = entry as Facility;
		return (others as Facility[]).filter((f) => f.place_id === place_id);
	}
	return others;
}
