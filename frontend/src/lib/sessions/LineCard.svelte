<script lang="ts">
	import type { AmmoType, Item, Lists } from '#lib/api/client.ts';
	import type { StockBox } from '#lib/calc/allocation.ts';
	import { countOf } from '#lib/ammo/view.ts';
	import { discreet } from '#lib/discreet.svelte.ts';
	import { formatCount } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button, Picker, Stepper, TextField } from '#lib/ui/index.ts';
	import BoxChoice from './BoxChoice.svelte';
	import {
		boxesOf,
		calibreOptions,
		pickedAmmo,
		productOptions,
		takenText,
		weaponOptions
	} from './choices.ts';
	import {
		changed,
		chosenOf,
		fits,
		FOREIGN,
		roundsOf,
		SHOT_CHIPS,
		type LinePreview,
		type LineValues
	} from './form.ts';

	interface Props {
		number: number;
		line: LineValues;
		lists: Lists;
		/** Weapons of the inventory: own and borrowed, active. */
		weapons: Item[];
		types: AmmoType[];
		/** The boxes as this session sees them. */
		stock: StockBox[];
		recentWeapons: string[];
		recentProducts: string[];
		preview: LinePreview | null;
		/** The message of a field of this line, if it was rejected. */
		error: (field: string) => string | undefined;
		onchange: (line: LineValues) => void;
		onduplicate?: () => void;
		onremove?: () => void;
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
		onduplicate,
		onremove
	}: Props = $props();

	const set = (part: Partial<LineValues>) => onchange(changed(line, part));

	const weapon = $derived(weapons.find((w) => w.id === line.weapon));
	const type = $derived(types.find((t) => t.id === line.ammo));
	const options = $derived(weaponOptions(line.weapon, weapons, lists, recentWeapons, discreet.on));
	const products = $derived(
		productOptions(line.ammo, weapon, types, lists, recentProducts, discreet.on)
	);
	const calibres = $derived(calibreOptions(line.foreignCalibre, weapon, lists));

	/** The rounds of a box of the product: its usual size, else that of the next box. */
	const wholeBox = $derived(
		type
			? (type.default_rounds ??
					(preview?.takes[0]?.box ?? stock.find((b) => b.product === type.id))?.size ??
					null)
			: null
	);

	const ofProduct = $derived(boxesOf(stock, line.ammo));
	const rounds = $derived(roundsOf(line, types));
	const choice = $derived(chosenOf(line));
	const choosing = $derived(choice.chosen.length > 0 || choice.sum === null);
	const taken = $derived(takenText(preview));
	/** Opened by hand: stays open when its fields are emptied again. */
	let defectsOpened = $state(false);
	const defectsOpen = $derived(
		line.defective !== '' ||
			line.cause !== '' ||
			error('defective') !== undefined ||
			error('defect_cause') !== undefined
	);
	const id = $props.id();
</script>

<section class="card" aria-label={m.ses_line({ number: String(number) })}>
	<h2>{m.ses_line({ number: String(number) })}</h2>
	<Picker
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
	<Picker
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
			label={m.ses_ammo_foreign_calibre()}
			options={calibres}
			selected={line.foreignCalibre}
			onpick={(picked) => set({ foreignCalibre: picked })}
		/>
		{#if !fits(line.foreignCalibre, weapon, lists)}
			<p class="warning" role="status">{m.ses_ammo_misfit()}</p>
		{/if}
	{/if}
	<Stepper
		label={m.ses_shots()}
		chips={SHOT_CHIPS}
		error={error('shots')}
		bind:value={() => line.shots, (value) => set({ shots: value })}
	/>
	{#if wholeBox}
		<Button
			variant="outline"
			aria-pressed={countOf(line.shots) === wholeBox}
			onclick={() => set({ shots: String(wholeBox) })}
		>
			{m.ses_whole_box({ rounds: formatCount(wholeBox) })}
		</Button>
	{/if}
	{#if type?.reusable || line.lost !== ''}
		<Stepper
			label={m.ses_lost()}
			error={error('consumed')}
			bind:value={() => line.lost, (value) => set({ lost: value })}
		/>
	{/if}
	{#if taken}<p class="muted" role="status">{m.ses_from_boxes({ boxes: taken })}</p>{/if}
	{#if preview && preview.unallocated > 0}
		<p class="warning" role="status">
			{line.keep
				? m.ses_short_kept({ count: formatCount(preview.unallocated) })
				: m.ses_short({ count: formatCount(preview.unallocated) })}
		</p>
	{/if}

	{#if type && ofProduct.length > 0}
		<details open={choosing || error('boxes') !== undefined}>
			<summary>{m.ses_choose()}</summary>
			<div class="stack">
				<BoxChoice
					{line}
					{stock}
					boxes={ofProduct}
					{rounds}
					error={error('boxes')}
					onchosen={(chosen) => set({ chosen })}
				/>
			</div>
		</details>
	{/if}

	<label class="check">
		<input
			type="checkbox"
			checked={line.approximate}
			onchange={(event) => set({ approximate: event.currentTarget.checked })}
		/>
		<span>{m.ses_approximate()}</span>
	</label>
	<details
		open={defectsOpened || defectsOpen}
		ontoggle={(event) => (defectsOpened = event.currentTarget.open)}
	>
		<summary>{m.ses_defective_title()}</summary>
		<div class="stack">
			<Stepper
				label={m.ses_defective()}
				hint={m.ses_defective_hint()}
				error={error('defective')}
				bind:value={() => line.defective, (value) => set({ defective: value })}
			/>
			<TextField
				label={m.items_optional({ label: m.ses_defect_cause() })}
				hint={m.ses_defect_cause_hint()}
				autocomplete="off"
				maxlength={200}
				error={error('defect_cause')}
				bind:value={() => line.cause, (value) => set({ cause: value })}
			/>
		</div>
	</details>
	<div class="area">
		<label for="{id}-note">{m.items_optional({ label: m.ses_line_note() })}</label>
		<textarea
			id="{id}-note"
			rows="1"
			maxlength={1000}
			bind:value={() => line.note, (value) => set({ note: value })}></textarea>
	</div>
	{#if onduplicate || onremove}
		<div class="actions">
			{#if onduplicate}
				<Button variant="plain" onclick={onduplicate}>
					{m.ses_line_duplicate({ number: String(number) })}
				</Button>
			{/if}
			{#if onremove}
				<Button variant="plain" onclick={onremove}>
					{m.ses_line_remove({ number: String(number) })}
				</Button>
			{/if}
		</div>
	{/if}
</section>

<style>
	p {
		margin: 0;
	}
</style>
