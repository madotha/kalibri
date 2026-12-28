import type { Category, ListEntry, ListName, Lists, Subcategory } from '#lib/api/client.ts';
import { m } from '#lib/paraglide/messages.js';

/** The five lists of the settings page; subcategories are shown under their category. */
export type Section = 'items' | 'ammo' | 'manufacturers' | 'vendors' | 'calibres';

export const sectionLabel = (section: Section): string =>
	({
		items: m.lists_item_categories,
		ammo: m.lists_ammo_categories,
		manufacturers: m.lists_manufacturers,
		vendors: m.lists_vendors,
		calibres: m.lists_calibres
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

/** What an entry may be merged into: the same list, and for categories and subcategories what belongs together. */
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
	return others;
}
