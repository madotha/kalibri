<script lang="ts">
	import type { AmmoPreview, Item, WeaponAction, WeaponPreview } from '#lib/api/client.ts';
	import { productOption } from '#lib/ammo/view.ts';
	import { itemName } from '#lib/items/view.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { formatCount } from '#lib/number.ts';
	import { Button } from '#lib/ui/index.ts';
	import Select from './Select.svelte';
	import type { Wizard } from './wizard.svelte.ts';

	/**
	 * The weapons and ammunition of usage rows (concept/flows.md 6): each weapon is mapped to one of the inventory,
	 * created (also as a borrowed weapon) or kept as a foreign weapon; each ammunition names a product or stays foreign
	 * text. The rows book no stock either way.
	 */
	let { wizard, onnext }: { wizard: Wizard; onnext: () => void } = $props();

	const preview = $derived(wizard.preview!);
	const categories = $derived(
		(wizard.lists?.categories ?? []).filter((c) => c.scope === 'item' && c.kind === 'shooting')
	);

	const weaponName = (item: Item): string => {
		const name = itemName(item, wizard.lists, false);
		const labelled = item.label ? `${name} (${item.label})` : name;
		return item.ownership === 'borrowed' ? m.ses_weapon_borrowed({ name: labelled }) : labelled;
	};

	/** What happens without a choice: what the first preview proposed. */
	function weaponProposal(weapon: WeaponPreview): string {
		const first = wizard.proposed.weapons[weapon.key] ?? weapon;
		if (first.status === 'ambiguous') return m.imp_w_choose();
		if (first.item) return m.imp_w_found({ name: first.item.name });
		return m.imp_w_keep_foreign();
	}

	function weaponOptions(weapon: WeaponPreview) {
		const candidates = new Set(weapon.candidates.map((c) => c.id));
		const sorted = [...wizard.weapons].sort(
			(a, b) => Number(candidates.has(b.id)) - Number(candidates.has(a.id))
		);
		return [
			{ value: '', label: weaponProposal(weapon) },
			{ value: 'create', label: m.imp_w_create() },
			{ value: 'create_borrowed', label: m.imp_w_create_borrowed() },
			{ value: 'foreign', label: m.imp_w_foreign() },
			...sorted.map((item) => ({
				value: `map:${item.id}`,
				label: m.imp_w_map({ name: weaponName(item) })
			}))
		];
	}

	function weaponSelected(weapon: WeaponPreview): string {
		const choice = wizard.matching.weapons[weapon.key];
		if (!choice) return '';
		return choice.action === 'map' ? `map:${choice.item_id ?? ''}` : choice.action;
	}

	function pickWeapon(weapon: WeaponPreview, next: string) {
		if (next === '') wizard.chooseWeapon(weapon.key, null);
		else if (next.startsWith('map:')) {
			wizard.chooseWeapon(weapon.key, { action: 'map', item_id: next.slice(4) });
		} else {
			wizard.chooseWeapon(weapon.key, { action: next as WeaponAction });
		}
	}

	const creates = (weapon: WeaponPreview) =>
		weapon.action === 'create' || weapon.action === 'create_borrowed';

	function pickCategory(weapon: WeaponPreview, category: string) {
		const choice = wizard.matching.weapons[weapon.key];
		if (choice) wizard.chooseWeapon(weapon.key, { ...choice, category_id: category });
	}

	function weaponOutcome(weapon: WeaponPreview): string {
		if (weapon.status === 'ambiguous' && !weapon.action) return m.imp_w_ambiguous();
		switch (weapon.action) {
			case 'create':
				return m.imp_w_will_create();
			case 'create_borrowed':
				return m.imp_w_will_create_borrowed();
			case 'foreign':
				return m.imp_w_will_foreign({ name: weapon.foreign_weapon ?? '' });
			default:
				return m.imp_w_will_map({ name: weapon.item?.name ?? '' });
		}
	}

	const ammoTitle = (ammo: AmmoPreview): string =>
		[ammo.brand, ammo.description].filter(Boolean).join(' ') +
		(ammo.calibre ? ` (${ammo.calibre})` : '');

	function ammoProposal(ammo: AmmoPreview): string {
		const first = wizard.proposed.ammo[ammo.key] ?? ammo;
		return first.product ? m.imp_a_found({ name: first.product.name }) : m.imp_a_keep_foreign();
	}

	function ammoOptions(ammo: AmmoPreview) {
		const lists = wizard.lists;
		const first = wizard.proposed.ammo[ammo.key] ?? ammo;
		return [
			{ value: '', label: ammoProposal(ammo) },
			...(first.product ? [{ value: 'foreign', label: m.imp_a_foreign() }] : []),
			...(lists
				? wizard.products
						.filter((t) => !t.hidden || wizard.matching.ammo[ammo.key]?.ammo_type_id === t.id)
						.map((t) => ({
							value: t.id,
							label: m.imp_a_use({ name: productOption(t, lists).label })
						}))
						.sort((a, b) => a.label.localeCompare(b.label))
				: [])
		];
	}

	function ammoSelected(ammo: AmmoPreview): string {
		const choice = wizard.matching.ammo[ammo.key];
		if (!choice) return '';
		return choice.ammo_type_id ?? 'foreign';
	}
</script>

<p class="imp-muted">{m.imp_matching_intro()}</p>

{#if preview.weapons.length > 0}
	<section aria-labelledby="weapons">
		<h3 id="weapons">{m.imp_w_title()}</h3>
		<ul class="imp-cards">
			{#each preview.weapons as weapon (weapon.key)}
				<li>
					<h3>{weapon.title}</h3>
					<p class="imp-muted">
						{[
							weapon.calibre,
							weapon.has_serial ? m.imp_w_has_serial() : '',
							m.imp_w_rows({ rows: formatCount(weapon.rows) })
						]
							.filter(Boolean)
							.join(' · ')}
					</p>
					<Select
						label={m.imp_w_label({ name: weapon.title })}
						value={weaponSelected(weapon)}
						options={weaponOptions(weapon)}
						onchange={(next) => pickWeapon(weapon, next)}
					/>
					{#if creates(weapon) && categories.length > 1}
						<Select
							label={m.imp_w_category({ name: weapon.title })}
							value={wizard.matching.weapons[weapon.key]?.category_id ?? categories[0].id}
							options={categories.map((c) => ({ value: c.id, label: c.name }))}
							onchange={(next) => pickCategory(weapon, next)}
						/>
					{/if}
					<p class={weapon.status === 'ambiguous' && !weapon.action ? 'imp-error' : 'imp-muted'}>
						{weaponOutcome(weapon)}
					</p>
				</li>
			{/each}
		</ul>
	</section>
{/if}

{#if preview.ammo.length > 0}
	<section aria-labelledby="ammo">
		<h3 id="ammo">{m.imp_a_title()}</h3>
		<ul class="imp-cards">
			{#each preview.ammo as ammo (ammo.key)}
				<li>
					<h3>{ammoTitle(ammo)}</h3>
					<Select
						label={m.imp_w_label({ name: ammoTitle(ammo) })}
						value={ammoSelected(ammo)}
						options={ammoOptions(ammo)}
						onchange={(next) => wizard.chooseAmmo(ammo.key, next === '' ? null : next)}
					/>
					<p class="imp-muted">
						{ammo.action === 'use_existing'
							? m.imp_a_will_use({ name: ammo.product?.name ?? '' })
							: m.imp_a_will_foreign({ name: ammo.foreign_ammo ?? '' })}
						· {m.imp_w_rows({ rows: formatCount(ammo.rows) })}
					</p>
				</li>
			{/each}
		</ul>
	</section>
{/if}

<div class="imp-actions">
	<Button onclick={onnext} disabled={wizard.busy || wizard.stale}>{m.action_continue()}</Button>
	<Button
		variant="tinted"
		onclick={() => (wizard.step = preview.products.length > 0 ? 'products' : 'lists')}
	>
		{m.imp_previous()}
	</Button>
	<Button variant="plain" onclick={() => wizard.cancel()}>{m.imp_cancel()}</Button>
</div>

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
</style>
