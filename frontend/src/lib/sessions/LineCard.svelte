<script lang="ts">
	import type { AmmoType, Item, Lists } from '#lib/api/client.ts';
	import type { StockBox } from '#lib/calc/allocation.ts';
	import { countOf, productName, productOption } from '#lib/ammo/view.ts';
	import { discreet, HIDDEN } from '#lib/discreet.svelte.ts';
	import { itemName } from '#lib/items/view.ts';
	import { formatCount, formatDate } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button, NumberInput, Picker, Stepper, TextField } from '#lib/ui/index.ts';
	import {
		changed,
		chosenOf,
		fits,
		FOREIGN,
		olderThan,
		roundsOf,
		SHOT_CHIPS,
		sortProducts,
		sortWeapons,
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
	const nameOfWeapon = (item: Item) => {
		const name = itemName(item, lists, discreet.on);
		return item.ownership === 'borrowed' ? m.ses_weapon_borrowed({ name }) : name;
	};
	const weaponOptions = $derived([
		...sortWeapons(weapons, recentWeapons, nameOfWeapon).map((item) => ({
			id: item.id,
			label: nameOfWeapon(item)
		})),
		// A weapon that went to the trash since the session was saved stays on its line.
		...(line.weapon && line.weapon !== FOREIGN && !weapon
			? [{ id: line.weapon, label: m.ses_weapon_trashed() }]
			: []),
		{ id: FOREIGN, label: m.ses_weapon_foreign() }
	]);

	const count = (value: number) => (discreet.on ? HIDDEN : formatCount(value));
	const productOptions = $derived([
		...sortProducts(
			types.filter((t) => !t.hidden || t.id === line.ammo),
			weapon,
			lists,
			recentProducts,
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
	]);
	const calibres = $derived(
		lists.calibres
			.filter((c) => !c.hidden || c.id === line.foreignCalibre)
			.map((c) => ({ id: c.id, label: c.name, aliases: c.aliases }))
	);

	function pickProduct(id: string) {
		// Foreign ammunition is most likely in the weapon's calibre.
		set(
			id === FOREIGN
				? { ammo: id, foreignCalibre: line.foreignCalibre || (weapon?.calibre_ids[0] ?? '') }
				: { ammo: id }
		);
	}

	/** The rounds of a box of the product: its usual size, else that of the next box. */
	const wholeBox = $derived(
		type
			? (type.default_rounds ??
					(preview?.takes[0]?.box ?? stock.find((b) => b.product === type.id))?.size ??
					null)
			: null
	);

	const ofProduct = $derived(
		stock
			.filter((b) => b.product === line.ammo && b.available > 0)
			.sort(
				(a, b) =>
					Number(a.available >= a.size) - Number(b.available >= b.size) ||
					a.purchased.localeCompare(b.purchased) ||
					a.boxNo - b.boxNo
			)
	);
	/** Per chosen box: the number of an older one that was not chosen. */
	const older = $derived(
		new Map(
			ofProduct.flatMap((box) => {
				const number = olderThan(stock, line, box.id);
				return number === null ? [] : [[box.id, number] as const];
			})
		)
	);
	const rounds = $derived(roundsOf(line, types));
	const choice = $derived(chosenOf(line));
	const choosing = $derived(choice.chosen.length > 0 || choice.sum === null);
	const taken = $derived(
		(preview?.takes ?? [])
			.map((t) =>
				m.ses_from_box({
					number: `#${t.box.boxNo}`,
					rounds: formatCount(t.rounds),
					held: formatCount(t.held)
				})
			)
			.join(', ')
	);
	const id = $props.id();
</script>

<section class="card" aria-label={m.ses_line({ number: String(number) })}>
	<h2>{m.ses_line({ number: String(number) })}</h2>
	<Picker
		label={m.ses_weapon()}
		options={weaponOptions}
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
		options={productOptions}
		selected={line.ammo}
		onpick={pickProduct}
		error={error('ammo_type_id')}
	/>
	{#if type && !fits(type, weapon, lists)}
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
				<p class="muted">{m.ses_choose_auto()}</p>
				{#each ofProduct as box (box.id)}
					<div>
						<NumberInput
							label={m.ses_choose_box({ number: `#${box.boxNo}` })}
							mode="numeric"
							decimals={0}
							hint={m.ses_choose_box_info({
								left: formatCount(box.available),
								date: formatDate(box.purchased)
							})}
							bind:value={
								() => line.chosen[box.id] ?? '',
								(value) => set({ chosen: { ...line.chosen, [box.id]: value } })
							}
						/>
						{#if older.has(box.id)}
							<p class="warning" role="status">
								{m.ses_older({ number: `#${older.get(box.id)}` })}
							</p>
						{/if}
					</div>
				{/each}
				{#if choosing && rounds !== null}
					<p class={{ muted: choice.sum === rounds, error: choice.sum !== rounds }} role="status">
						{m.ses_choose_sum({
							chosen: formatCount(choice.sum ?? 0),
							total: formatCount(rounds)
						})}
					</p>
				{/if}
				{#if error('boxes')}<p class="error">{error('boxes')}</p>{/if}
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
