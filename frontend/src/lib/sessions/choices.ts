/*
 * What one line of a session can be picked from and what it says about its boxes: shared by the phone's cards
 * (LineCard.svelte) and the desktop's table (LineRow.svelte), so that both offer the same, in the same order.
 */
import type { AmmoType, Item, Lists } from '#lib/api/client.ts';
import type { StockBox } from '#lib/calc/allocation.ts';
import { productName, productOption } from '#lib/ammo/view.ts';
import { HIDDEN } from '#lib/discreet.svelte.ts';
import { itemName } from '#lib/items/view.ts';
import { formatCount } from '#lib/number.ts';
import { m } from '#lib/paraglide/messages.js';
import { FOREIGN, sortCalibres, sortProducts, sortWeapons, type LinePreview } from './form.ts';

/** `picked`: the weapon of the line, which may have gone to the trash since the session was saved. */
export function weaponOptions(
	picked: string,
	weapons: Item[],
	lists: Lists,
	recent: string[],
	discreet: boolean
) {
	const name = (item: Item) => {
		const own = itemName(item, lists, discreet);
		return item.ownership === 'borrowed' ? m.ses_weapon_borrowed({ name: own }) : own;
	};
	return [
		...sortWeapons(weapons, recent, name).map((item) => ({ id: item.id, label: name(item) })),
		// A weapon that went to the trash since the session was saved stays on its line.
		...(picked && picked !== FOREIGN && !weapons.some((w) => w.id === picked)
			? [{ id: picked, label: m.ses_weapon_trashed() }]
			: []),
		{ id: FOREIGN, label: m.ses_weapon_foreign() }
	];
}

/** `picked`: the product of the line, offered even when it is hidden. */
export function productOptions(
	picked: string,
	weapon: Item | undefined,
	types: AmmoType[],
	lists: Lists,
	recent: string[],
	discreet: boolean
) {
	const count = (value: number) => (discreet ? HIDDEN : formatCount(value));
	return [
		...sortProducts(
			types.filter((t) => !t.hidden || t.id === picked),
			weapon,
			lists,
			recent,
			(t) => productName(t, lists)
		).map((t) => {
			const option = productOption(t, lists);
			return t.rounds > 0
				? {
						...option,
						label: m.ses_ammo_stock({
							product: option.label,
							rounds: count(t.rounds),
							boxes: count(t.boxes)
						}),
						aliases: [option.label, ...option.aliases]
					}
				: option;
		}),
		{ id: FOREIGN, label: m.ses_ammo_foreign() }
	];
}

/** `picked`: the calibre of the line, offered even when it is hidden. */
export const calibreOptions = (picked: string, weapon: Item | undefined, lists: Lists) =>
	sortCalibres(
		lists.calibres.filter((c) => !c.hidden || c.id === picked),
		weapon,
		lists
	).map((c) => ({ id: c.id, label: c.name, aliases: c.aliases }));

/** Foreign ammunition is most likely in the weapon's calibre. */
export const pickedAmmo = (id: string, calibre: string, weapon: Item | undefined) =>
	id === FOREIGN
		? { ammo: id, foreignCalibre: calibre || (weapon?.calibre_ids[0] ?? '') }
		: { ammo: id };

/** The boxes of a product that still hold rounds, in the order they are booked: open ones first, then the oldest. */
export const boxesOf = (stock: StockBox[], product: string): StockBox[] =>
	stock
		.filter((b) => b.product === product && b.available > 0)
		.sort(
			(a, b) =>
				Number(a.available >= a.size) - Number(b.available >= b.size) ||
				a.purchased.localeCompare(b.purchased) ||
				a.boxNo - b.boxNo
		);

/** "#64 (20 von 20), #65 (10 von 50)", or empty. */
export const takenText = (preview: LinePreview | null): string =>
	(preview?.takes ?? [])
		.map((t) =>
			m.ses_from_box({
				number: `#${t.box.boxNo}`,
				rounds: formatCount(t.rounds),
				held: formatCount(t.held)
			})
		)
		.join(', ');
