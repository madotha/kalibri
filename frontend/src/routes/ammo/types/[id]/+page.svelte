<script lang="ts">
	import { tick, untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import {
		api,
		type AmmoBox,
		type AmmoType,
		type Lists,
		type ProductDefects,
		type TakenNumber
	} from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import '#lib/ammo/ammo.css';
	import BoxRows from '#lib/ammo/BoxRows.svelte';
	import { failureHere } from '#lib/ammo/fail.ts';
	import ProductForm from '#lib/ammo/ProductForm.svelte';
	import TakenNumbers from '#lib/ammo/TakenNumbers.svelte';
	import { calibreName, oldestBoxes, productName } from '#lib/ammo/view.ts';
	import { discreet, HIDDEN } from '#lib/discreet.svelte.ts';
	import { formatCount, formatDate, formatMoney } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { Button, DiscreetSwitch, Picker } from '#lib/ui/index.ts';

	let { data } = $props();

	/** One product (Munitionssorte): its stock, the stock count, editing, merging and deleting. */
	const id = $derived(page.params.id ?? '');
	let type = $state<AmmoType | null>(null);
	let types = $state<AmmoType[]>([]);
	let boxes = $state<AmmoBox[]>([]);
	let defects = $state<ProductDefects | null>(null);
	let lists = $state<Lists | null>(null);
	let showEmpty = $state(false);
	let message = $state('');
	let notice = $state('');
	let open = $state<'edit' | 'merge' | 'delete' | null>(null);
	let into = $state('');
	let taken = $state<TakenNumber[]>([]);
	let busy = $state(false);

	async function failed(caught: unknown) {
		const failure = await failureHere(caught);
		if (failure) message = failureMessage(failure);
	}

	async function load(which: string = id) {
		try {
			const [products, found, all, defective] = await Promise.all([
				api.ammoTypes(),
				api.ammoBoxes({ ammo_type_id: which, state: showEmpty ? 'all' : 'stock' }),
				api.lists(),
				// A product that is not there answers 404 here too; the list above says so.
				api.ammoTypeDefects(which).catch(() => null)
			]);
			if (which !== id) return;
			types = products;
			type = products.find((t) => t.id === which) ?? null;
			[boxes, lists, defects] = [found, all, defective];
			message = type ? '' : m.error_not_found();
		} catch (caught) {
			await failed(caught);
		}
	}

	$effect(() => {
		const which = id;
		untrack(() => {
			type = null;
			notice = '';
			open = null;
			void load(which);
		});
	});
	onPullRefresh(() => load());

	const targets = $derived(
		types
			.filter((t) => type && t.id !== type.id && t.calibre_id === type.calibre_id)
			.map((t) => ({ id: t.id, label: productName(t, lists) }))
	);
	const target = $derived(targets.find((t) => t.id === into));
	const count = (value: number) => (discreet.on ? HIDDEN : formatCount(value));
	/** The newest defects listed; a bad batch shows among them. */
	const DEFECTS_SHOWN = 20;

	function show(part: typeof open) {
		open = part;
		into = '';
		taken = [];
		message = '';
		notice = '';
	}

	async function saved() {
		open = null;
		notice = m.lists_saved();
		await load();
		await tick();
		document.getElementById('notice')?.focus();
	}

	async function merge() {
		if (!type || !target) return;
		busy = true;
		taken = [];
		message = '';
		try {
			const kept = await api.mergeAmmoType(type.id, target.id);
			await goto(resolve('/ammo/types/[id]', { id: kept.id }));
			await tick();
			notice = m.lists_merged();
		} catch (caught) {
			const failure = await failureHere(caught);
			if (!failure) return;
			if (failure.kind === 'problem' && failure.code === 'box_number_taken') {
				taken = failure.taken ?? [];
			} else if (failure.kind === 'problem' && failure.code === 'merge_mismatch') {
				message = m.ammo_merge_mismatch();
			} else message = failureMessage(failure);
		} finally {
			busy = false;
		}
	}

	async function remove() {
		if (!type) return;
		busy = true;
		try {
			await api.deleteAmmoType(type.id);
			await goto(resolve('/ammo'));
		} catch (caught) {
			open = null;
			await failed(caught);
		} finally {
			busy = false;
		}
	}
</script>

<main class="page ammo">
	<div class="top">
		<a href={resolve('/ammo')}>{m.ammo_back()}</a>
		<DiscreetSwitch />
	</div>
	{#if message}<p class="message" role="alert">{message}</p>{/if}

	{#if type && lists}
		<h1 class="page-title">{productName(type, lists)}</h1>
		<p class="part muted">
			{calibreName(lists, type.calibre_id)} ·
			{m.ammo_summary({ rounds: count(type.rounds), boxes: count(type.boxes) })} ·
			{m.ammo_next_number({ number: `#${type.next_box_no}` })}
			{#if type.default_price_rappen != null && !discreet.on}
				· {formatMoney(type.default_price_rappen)}
			{/if}
			{#if type.hidden}<span class="badge">{m.lists_hidden_badge()}</span>{/if}
		</p>
		{#if notice}<p id="notice" class="part notice" role="status" tabindex="-1">{notice}</p>{/if}

		{#if open === 'edit' && data.me}
			<div class="part card">
				<ProductForm
					{lists}
					{type}
					userId={data.me.id}
					reload={() => load()}
					onsaved={saved}
					oncancel={() => (open = null)}
				/>
			</div>
		{:else if open === 'merge'}
			<div class="part card stack">
				<h2>{m.lists_merge_title()}</h2>
				<Picker
					label={m.lists_merge_into()}
					options={targets}
					selected={into}
					onpick={(picked) => {
						into = picked;
						taken = [];
					}}
					hint={m.ammo_merge_hint()}
				/>
				{#if target}
					<p>
						{m.lists_merge_confirm({ from: productName(type, lists), into: target.label })}
					</p>
				{/if}
				{#if taken.length > 0}<TakenNumbers {taken} lead={m.ammo_merge_taken()} />{/if}
				<div class="actions">
					<Button disabled={busy || !target} onclick={merge}>{m.lists_merge_submit()}</Button>
					<Button variant="plain" onclick={() => show(null)}>{m.action_cancel()}</Button>
				</div>
			</div>
		{:else if open === 'delete'}
			<div class="part warning" role="alert">
				<p>{m.lists_delete_confirm({ name: productName(type, lists) })}</p>
				<div class="actions">
					<Button variant="tinted" onclick={() => show(null)}>{m.action_cancel()}</Button>
					<Button variant="danger" disabled={busy} onclick={remove}>
						{m.lists_delete_submit()}
					</Button>
				</div>
			</div>
		{:else}
			<div class="part actions">
				<Button href={`${resolve('/ammo/purchase')}?type=${type.id}`}>{m.ammo_buy()}</Button>
				<Button href={resolve('/ammo/types/[id]/count', { id: type.id })}>
					{m.ammo_count()}
				</Button>
				<Button variant="tinted" onclick={() => show('edit')}>{m.items_edit()}</Button>
				<Button variant="tinted" onclick={() => show('merge')}>{m.lists_merge_title()}</Button>
				<Button variant="danger" onclick={() => show('delete')}>{m.lists_delete()}</Button>
			</div>
		{/if}

		<section aria-labelledby="boxes">
			<h2 id="boxes">{m.ammo_boxes()}</h2>
			<label class="check">
				<input
					type="checkbox"
					checked={showEmpty}
					onchange={(event) => {
						showEmpty = event.currentTarget.checked;
						void load();
					}}
				/>
				<span>{m.ammo_show_empty()}</span>
			</label>
			{#if boxes.length > 0}
				<BoxRows {boxes} oldest={oldestBoxes(boxes)} />
			{:else}
				<p class="muted">{m.ammo_no_boxes()}</p>
			{/if}
		</section>

		{#if defects && defects.rounds > 0}
			<section aria-labelledby="defects">
				<h2 id="defects">{m.ammo_defects()}</h2>
				<p>{m.ammo_defects_total({ count: count(defects.rounds) })}</p>
				<ul class="card rows">
					{#each defects.entries.slice(0, DEFECTS_SHOWN) as entry, index (index)}
						<li>
							<a
								class="row"
								href={entry.session_id
									? resolve('/sessions/[id]', { id: entry.session_id })
									: resolve('/ammo/boxes/[id]', { id: entry.box_id ?? '' })}
							>
								<span class="main">
									{formatDate(entry.date)} ·
									{m.ses_defective_count({ count: count(entry.rounds) })}
								</span>
								<span class="muted">
									{entry.cause ?? m.ses_defect_unknown()} ·
									{entry.session_id
										? m.ammo_defect_in_session()
										: m.ammo_defect_in_box({ number: `#${entry.box_no ?? ''}` })}
								</span>
							</a>
						</li>
					{/each}
				</ul>
				{#if defects.entries.length > DEFECTS_SHOWN}
					<p class="muted">
						{m.ammo_defects_more({ count: formatCount(defects.entries.length - DEFECTS_SHOWN) })}
					</p>
				{/if}
			</section>
		{/if}
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>
