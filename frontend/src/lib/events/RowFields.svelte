<script lang="ts">
	import type { AmmoType, Item, Lists } from '#lib/api/client.ts';
	import type { StockBox } from '#lib/calc/allocation.ts';
	import { discreet } from '#lib/discreet.svelte.ts';
	import { formatCount } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import {
		boxesOf,
		calibreOptions,
		pickedAmmo,
		productOptions,
		weaponOptions
	} from '#lib/sessions/choices.ts';
	import { fits, FOREIGN } from '#lib/sessions/form.ts';
	import { Picker, TextField } from '#lib/ui/index.ts';
	import { KEPT, type ShotRow } from './shots.ts';

	interface Props {
		/** Which part of the row: the desktop's table has a cell for each, a card shows all. */
		part: 'weapon' | 'ammo' | 'box';
		row: ShotRow;
		lists: Lists;
		weapons: Item[];
		types: AmmoType[];
		stock: StockBox[];
		recentWeapons: string[];
		recentProducts: string[];
		error: (field: string) => string | undefined;
		onchange: (part: Partial<ShotRow>) => void;
		/** In the table: keyboard entry, the labels are the column headers. */
		table?: boolean;
	}

	let {
		part,
		row,
		lists,
		weapons,
		types,
		stock,
		recentWeapons,
		recentProducts,
		error,
		onchange,
		table = false
	}: Props = $props();

	const weapon = $derived(weapons.find((w) => w.id === row.weapon));
	const type = $derived(types.find((t) => t.id === row.ammo));
	const boxes = $derived([
		{ id: '', label: m.ev_box_auto() },
		...(row.box === KEPT ? [{ id: KEPT, label: m.ev_box_kept() }] : []),
		...boxesOf(stock, row.ammo).map((b) => ({
			id: b.id,
			label: m.ev_box_option({ number: `#${b.boxNo}`, left: formatCount(b.available) })
		}))
	]);
</script>

{#if part === 'weapon'}
	<Picker
		keyboard={table}
		hideLabel={table}
		label={m.ses_weapon()}
		options={weaponOptions(row.weapon, weapons, lists, recentWeapons, discreet.on)}
		selected={row.weapon}
		onpick={(picked) => onchange({ weapon: picked })}
		error={error('item_id')}
	/>
	{#if row.weapon === FOREIGN}
		<TextField
			label={m.ses_weapon_foreign_name()}
			autocomplete="off"
			maxlength={100}
			error={error('foreign_weapon')}
			bind:value={() => row.foreignWeapon, (value) => onchange({ foreignWeapon: value })}
		/>
	{/if}
{:else if part === 'ammo'}
	<Picker
		keyboard={table}
		hideLabel={table}
		label={m.ses_ammo()}
		options={productOptions(row.ammo, weapon, types, lists, recentProducts, discreet.on)}
		selected={row.ammo}
		onpick={(picked) => {
			const next = pickedAmmo(picked, row.foreignCalibre, weapon);
			onchange(picked === row.ammo ? next : { ...next, box: '' });
		}}
		error={error('ammo_type_id')}
	/>
	{#if type && !fits(type.calibre_id, weapon, lists)}
		<p class="warning" role="status">{m.ses_ammo_misfit()}</p>
	{/if}
	{#if row.ammo === FOREIGN}
		<TextField
			label={m.ses_ammo_foreign_name()}
			autocomplete="off"
			maxlength={200}
			error={error('foreign_ammo')}
			bind:value={() => row.foreignAmmo, (value) => onchange({ foreignAmmo: value })}
		/>
		<Picker
			keyboard={table}
			label={m.ses_ammo_foreign_calibre()}
			options={calibreOptions(row.foreignCalibre, weapon, lists)}
			selected={row.foreignCalibre}
			onpick={(picked) => onchange({ foreignCalibre: picked })}
		/>
	{/if}
{:else if type}
	<Picker
		keyboard={table}
		hideLabel={table}
		label={m.ev_box()}
		options={boxes}
		selected={row.box}
		onpick={(picked) => onchange({ box: picked })}
	/>
{/if}
