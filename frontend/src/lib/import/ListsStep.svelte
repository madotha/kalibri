<script lang="ts">
	import type { ImportList, ItemKind, ListValue, VendorKind } from '#lib/api/client.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { formatCount } from '#lib/number.ts';
	import { Button } from '#lib/ui/index.ts';
	import { importListLabel } from './messages.ts';
	import { listKey } from './plan.ts';
	import Select from './Select.svelte';
	import type { Wizard } from './wizard.svelte.ts';

	let { wizard, onnext }: { wizard: Wizard; onnext: () => void } = $props();

	const LISTS: ImportList[] = [
		'category',
		'ammo_category',
		'subcategory',
		'manufacturer',
		'calibre',
		'vendor',
		'place',
		'facility'
	];
	const ITEM_KINDS: ItemKind[] = ['shooting', 'blade', 'tool', 'accessory', 'other'];
	const VENDOR_KINDS: VendorKind[] = ['shop', 'club', 'person', 'other'];

	const groups = $derived(
		LISTS.map((list) => ({
			list,
			values: (wizard.preview?.lists ?? []).filter((v) => v.list === list)
		})).filter((group) => group.values.length > 0)
	);

	const kindName = (kind: ItemKind): string =>
		({
			shooting: m.lists_kind_shooting,
			blade: m.lists_kind_blade,
			tool: m.lists_kind_tool,
			accessory: m.lists_kind_accessory,
			other: m.lists_kind_other
		})[kind]();
	const vendorName = (kind: VendorKind): string =>
		({
			shop: m.lists_vendor_shop,
			club: m.lists_vendor_club,
			person: m.lists_vendor_person,
			other: m.lists_vendor_other
		})[kind]();

	/** The category of a subcategory's existing entries. */
	function categoryOf(value: ListValue): string | undefined {
		if (value.category) return value.category.id;
		return wizard.preview?.lists.find((v) => v.list === 'category' && v.key === value.parent_key)
			?.existing?.id;
	}

	function entries(value: ListValue): { id: string; name: string }[] {
		const lists = wizard.lists;
		if (!lists) return [];
		switch (value.list) {
			case 'category':
				return lists.categories.filter((c) => c.scope === 'item');
			case 'ammo_category':
				return lists.categories.filter((c) => c.scope === 'ammo');
			case 'subcategory': {
				const category = categoryOf(value);
				return lists.subcategories.filter((s) => s.category_id === category);
			}
			case 'manufacturer':
				return lists.manufacturers;
			case 'vendor':
				return lists.vendors;
			case 'calibre':
				return lists.calibres;
			case 'place':
				return lists.places;
			case 'facility': {
				// The facilities of the place the value belongs to; none for a place to create.
				const place = wizard.preview?.lists.find(
					(v) => v.list === 'place' && v.key === value.parent_key
				);
				const chosen = place && wizard.choices[listKey(place)]?.use_id;
				const id = chosen || (place?.action === 'create' ? undefined : place?.existing?.id);
				return id ? lists.facilities.filter((f) => f.place_id === id) : [];
			}
		}
	}

	/** What happens without a choice: what the first preview proposed. */
	function proposal(value: ListValue): string {
		const first = wizard.defaults[listKey(value)] ?? value;
		const name = first.existing?.name ?? '';
		switch (first.action) {
			case 'create':
				return m.imp_v_create();
			case 'use_existing':
				return m.imp_v_existing({ name });
			case 'alias':
				return m.imp_v_alias({ name });
			case 'move':
				return m.imp_v_move({ name, category: first.category?.name ?? '' });
		}
	}

	function options(value: ListValue) {
		const first = wizard.defaults[listKey(value)] ?? value;
		const declinable = first.action === 'alias' || first.action === 'move';
		return [
			{ value: '', label: proposal(value) },
			...(declinable ? [{ value: 'create', label: m.imp_v_create() }] : []),
			...entries(value)
				.filter((entry) => declinable || entry.id !== first.existing?.id)
				.map((entry) => ({ value: `use:${entry.id}`, label: m.imp_v_use({ name: entry.name }) }))
		];
	}

	function selected(value: ListValue): string {
		const choice = wizard.choices[listKey(value)];
		if (choice?.use_id) return `use:${choice.use_id}`;
		return choice?.take_proposal === false ? 'create' : '';
	}

	function pick(value: ListValue, next: string) {
		if (next === 'create') wizard.choose(value, { take_proposal: false }, true);
		else if (next.startsWith('use:')) wizard.choose(value, { use_id: next.slice(4) }, true);
		else wizard.choose(value, {}, true);
	}
</script>

<p class="imp-muted">{m.imp_lists_intro()}</p>
{#each groups as group (group.list)}
	<section aria-labelledby="list-{group.list}">
		<h3 id="list-{group.list}">{importListLabel(group.list)}</h3>
		<ul class="imp-cards">
			{#each group.values as value (listKey(value))}
				<li>
					<Select
						label={m.imp_v_label({ name: value.name, rows: formatCount(value.rows) })}
						value={selected(value)}
						options={options(value)}
						onchange={(next) => pick(value, next)}
					/>
					{#if value.list === 'category' && value.action === 'create'}
						<Select
							label={m.imp_v_kind({ name: value.name })}
							value={value.category_kind ?? 'other'}
							options={ITEM_KINDS.map((kind) => ({ value: kind, label: kindName(kind) }))}
							onchange={(next) => wizard.choose(value, { category_kind: next as ItemKind })}
						/>
					{/if}
					{#if value.list === 'vendor' && value.action === 'create'}
						<Select
							label={m.imp_v_kind({ name: value.name })}
							value={value.vendor_kind ?? 'shop'}
							options={VENDOR_KINDS.map((kind) => ({ value: kind, label: vendorName(kind) }))}
							onchange={(next) => wizard.choose(value, { vendor_kind: next as VendorKind })}
						/>
					{/if}
					{#if value.list === 'calibre' && (value.action === 'alias' || wizard.choices[listKey(value)]?.alias === false)}
						<label class="imp-check">
							<input
								type="checkbox"
								checked={wizard.choices[listKey(value)]?.alias !== false}
								onchange={(event) => wizard.choose(value, { alias: event.currentTarget.checked })}
							/>
							<span>{m.imp_v_remember({ name: value.name })}</span>
						</label>
					{/if}
				</li>
			{/each}
		</ul>
	</section>
{/each}
<div class="imp-actions">
	<Button onclick={onnext} disabled={wizard.busy || wizard.stale}>{m.action_continue()}</Button>
	<Button variant="tinted" onclick={() => (wizard.step = 'columns')}>{m.imp_previous()}</Button>
	<Button variant="plain" onclick={() => wizard.cancel()}>{m.imp_cancel()}</Button>
</div>

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
</style>
