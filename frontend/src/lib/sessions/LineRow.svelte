<script lang="ts">
	import type { AmmoType, Item, Lists } from '#lib/api/client.ts';
	import type { StockBox } from '#lib/calc/allocation.ts';
	import { discreet } from '#lib/discreet.svelte.ts';
	import { formatCount } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button, NumberInput, Picker, TextField } from '#lib/ui/index.ts';
	import {
		boxesOf,
		calibreOptions,
		pickedAmmo,
		productOptions,
		takenText,
		weaponOptions
	} from './choices.ts';
	import { changed, fits, FOREIGN, type LinePreview, type LineValues } from './form.ts';

	interface Props {
		number: number;
		line: LineValues;
		lists: Lists;
		weapons: Item[];
		types: AmmoType[];
		stock: StockBox[];
		recentWeapons: string[];
		recentProducts: string[];
		preview: LinePreview | null;
		error: (field: string) => string | undefined;
		onchange: (line: LineValues) => void;
		/** Whether "Schachteln wählen" is open below the row. */
		choosing: boolean;
		onchoose: () => void;
		/** Whether the fields for defective rounds are shown (in the shots and the note column). */
		defects: boolean;
		ondefects: () => void;
		onremove: () => void;
	}

	let {
		number,
		line,
		lists,
		weapons,
		types,
		stock,
		recentWeapons,
		recentProducts,
		preview,
		error,
		onchange,
		choosing,
		onchoose,
		defects,
		ondefects,
		onremove
	}: Props = $props();

	/** One line of a session as a row of the desktop's table (concept/flows.md 3.2). */
	const set = (part: Partial<LineValues>) => onchange(changed(line, part));

	// The lines are read anew with every key; the lists of the pickers depend on these only.
	const weaponId = $derived(line.weapon);
	const ammoId = $derived(line.ammo);
	const weapon = $derived(weapons.find((w) => w.id === weaponId));
	const type = $derived(types.find((t) => t.id === ammoId));
	const options = $derived(weaponOptions(weaponId, weapons, lists, recentWeapons, discreet.on));
	const products = $derived(
		productOptions(ammoId, weapon, types, lists, recentProducts, discreet.on)
	);
	const calibres = $derived(calibreOptions(line.foreignCalibre, weapon, lists));
	const taken = $derived(takenText(preview));
	const choosable = $derived(type !== undefined && boxesOf(stock, ammoId).length > 0);
</script>

<td role="gridcell" data-col="weapon">
	<Picker
		keyboard
		hideLabel
		label={m.ses_weapon()}
		{options}
		selected={line.weapon}
		onpick={(picked) => set({ weapon: picked })}
		error={error('item_id')}
	/>
	{#if line.weapon === FOREIGN}
		<TextField
			label={m.ses_weapon_foreign_name()}
			autocomplete="off"
			maxlength={100}
			error={error('foreign_weapon')}
			bind:value={() => line.foreignWeapon, (value) => set({ foreignWeapon: value })}
		/>
	{/if}
</td>
<td role="gridcell" data-col="ammo">
	<Picker
		keyboard
		hideLabel
		label={m.ses_ammo()}
		options={products}
		selected={line.ammo}
		onpick={(picked) => set(pickedAmmo(picked, line.foreignCalibre, weapon))}
		error={error('ammo_type_id')}
	/>
	{#if type && !fits(type.calibre_id, weapon, lists)}
		<p class="warning" role="status">{m.ses_ammo_misfit()}</p>
	{/if}
	{#if line.ammo === FOREIGN}
		<TextField
			label={m.ses_ammo_foreign_name()}
			autocomplete="off"
			maxlength={200}
			error={error('foreign_ammo')}
			bind:value={() => line.foreignAmmo, (value) => set({ foreignAmmo: value })}
		/>
		<Picker
			keyboard
			label={m.ses_ammo_foreign_calibre()}
			options={calibres}
			selected={line.foreignCalibre}
			onpick={(picked) => set({ foreignCalibre: picked })}
		/>
		{#if !fits(line.foreignCalibre, weapon, lists)}
			<p class="warning" role="status">{m.ses_ammo_misfit()}</p>
		{/if}
	{/if}
</td>
<td role="gridcell" data-col="shots">
	<NumberInput
		hideLabel
		label={m.ses_shots()}
		mode="numeric"
		decimals={0}
		error={error('shots')}
		bind:value={() => line.shots, (value) => set({ shots: value })}
	/>
	{#if defects}
		<NumberInput
			label={m.ses_defective()}
			mode="numeric"
			decimals={0}
			error={error('defective')}
			bind:value={() => line.defective, (value) => set({ defective: value })}
		/>
	{/if}
	{#if type?.reusable || line.lost !== ''}
		<NumberInput
			label={m.ses_lost()}
			mode="numeric"
			decimals={0}
			error={error('consumed')}
			bind:value={() => line.lost, (value) => set({ lost: value })}
		/>
	{/if}
</td>
<td role="gridcell" data-col="note">
	<TextField
		hideLabel
		label={m.ses_line_note()}
		autocomplete="off"
		maxlength={1000}
		bind:value={() => line.note, (value) => set({ note: value })}
	/>
	{#if defects}
		<TextField
			label={m.items_optional({ label: m.ses_defect_cause() })}
			hint={m.ses_defect_cause_hint()}
			autocomplete="off"
			maxlength={200}
			error={error('defect_cause')}
			bind:value={() => line.cause, (value) => set({ cause: value })}
		/>
	{/if}
</td>
<td role="gridcell" data-col="boxes">
	{#if taken}<p class="muted" role="status">{m.ses_from_boxes({ boxes: taken })}</p>{/if}
	{#if preview && preview.unallocated > 0}
		<p class="warning" role="status">
			{line.keep
				? m.ses_short_kept({ count: formatCount(preview.unallocated) })
				: m.ses_short({ count: formatCount(preview.unallocated) })}
		</p>
	{/if}
	{#if error('boxes') && !choosing}<p class="error">{error('boxes')}</p>{/if}
	{#if choosable}
		<Button
			variant="plain"
			tabindex={-1}
			aria-expanded={choosing}
			aria-label={m.ses_choose_line({ number: String(number) })}
			onclick={onchoose}
		>
			{m.ses_choose()}
		</Button>
	{/if}
</td>
<td role="gridcell" data-col="tools">
	<div class="tools">
		<Button
			variant={line.approximate ? 'tinted' : 'plain'}
			tabindex={-1}
			aria-pressed={line.approximate}
			aria-label={m.ses_approximate_line({ number: String(number) })}
			onclick={() => set({ approximate: !line.approximate })}
		>
			{m.ses_approximately_short()}
		</Button>
		<Button
			variant={line.defective.trim() !== '' && line.defective.trim() !== '0' ? 'tinted' : 'plain'}
			tabindex={-1}
			aria-expanded={defects}
			aria-label={m.ses_defective_line({ number: String(number) })}
			onclick={ondefects}
		>
			{m.ses_defective_short()}
		</Button>
		<Button
			variant="plain"
			tabindex={-1}
			aria-label={m.ses_line_remove({ number: String(number) })}
			onclick={onremove}
		>
			<span aria-hidden="true">×</span>
		</Button>
	</div>
</td>

<style>
	p {
		margin: 0;
		font-size: var(--text-footnote);
	}
	.tools {
		display: flex;
		gap: var(--space-1);
		padding-block: var(--space-1);
	}
	.tools > :global(button) {
		padding-inline: var(--space-2);
	}
</style>
