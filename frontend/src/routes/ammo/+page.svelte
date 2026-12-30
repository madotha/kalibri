<script lang="ts">
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { api, type AmmoBox, type AmmoStock, type AmmoType, type Lists } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import '#lib/ammo/ammo.css';
	import BoxRows from '#lib/ammo/BoxRows.svelte';
	import { lastDeletedBox } from '#lib/ammo/deleted.svelte.ts';
	import { failureHere } from '#lib/ammo/fail.ts';
	import LowBadge from '#lib/ammo/LowBadge.svelte';
	import { calibreName, oldestBoxes, productName } from '#lib/ammo/view.ts';
	import { discreet, HIDDEN } from '#lib/discreet.svelte.ts';
	import { formatCount, formatMoney } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { Button, DiscreetSwitch } from '#lib/ui/index.ts';

	/**
	 * Munition (concept/flows.md 2, R-09, R-10): the stock by calibre, then product, then box, oldest first, with the
	 * oldest and the open boxes marked. With "Leere zeigen" also empty boxes and products without stock.
	 */
	let stock = $state<AmmoStock | null>(null);
	let types = $state<AmmoType[]>([]);
	let boxes = $state<AmmoBox[]>([]);
	let lists = $state<Lists | null>(null);
	let showEmpty = $state(false);
	let message = $state('');
	let notice = $state('');
	let undoId = $state<string | null>(null);

	let asked = 0;
	async function load() {
		const mine = ++asked;
		try {
			const [s, t, b, l] = await Promise.all([
				api.ammoStock(),
				api.ammoTypes(),
				api.ammoBoxes({ state: showEmpty ? 'all' : 'stock' }),
				api.lists()
			]);
			if (mine !== asked) return;
			[stock, types, boxes, lists] = [s, t, b, l];
			message = '';
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure && mine === asked) message = failureMessage(failure);
		}
	}

	onMount(() => {
		if (lastDeletedBox.id) {
			notice = m.ammo_box_deleted();
			undoId = lastDeletedBox.id;
			lastDeletedBox.id = null;
		}
		void load();
	});
	onPullRefresh(load);

	async function undo() {
		if (!undoId) return;
		try {
			await api.restoreAmmoBox(undoId);
			notice = m.items_restored();
			undoId = null;
			await load();
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure) message = failureMessage(failure);
		}
	}

	const oldest = $derived(oldestBoxes(boxes));
	/** The calibres with stock or a threshold, and with "Leere zeigen" every calibre of a product. */
	const sections = $derived.by(() => {
		if (!stock || !lists) return [];
		const shown = stock.calibres.map((c) => c.calibre_id);
		if (showEmpty) shown.push(...types.map((type) => type.calibre_id));
		return lists.calibres
			.filter((calibre) => shown.includes(calibre.id))
			.map((calibre) => ({
				id: calibre.id,
				stock: stock?.calibres.find((c) => c.calibre_id === calibre.id),
				products: types.filter((t) => t.calibre_id === calibre.id && (showEmpty || t.boxes > 0))
			}));
	});
	const count = (value: number) => (discreet.on ? HIDDEN : formatCount(value));
	const summary = (rounds: number, boxCount: number) =>
		m.ammo_summary({ rounds: count(rounds), boxes: count(boxCount) });
</script>

<main class="page ammo">
	<div class="top">
		<a href={resolve('/')}>{m.action_back()}</a>
		<DiscreetSwitch />
	</div>
	<h1 class="page-title">{m.ammo_title()}</h1>

	<div class="part stack">
		<Button href={resolve('/ammo/purchase')} size="large">{m.ammo_buy()}</Button>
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
	</div>

	{#if notice}
		<div class="part actions notice" role="status">
			<p>{notice}</p>
			{#if undoId}<Button variant="tinted" onclick={undo}>{m.items_undo()}</Button>{/if}
		</div>
	{/if}
	{#if message}<p class="message" role="alert">{message}</p>{/if}

	{#if stock && lists}
		{#if sections.length === 0}<p class="muted">{m.ammo_empty()}</p>{/if}
		{#each sections as section (section.id)}
			<section aria-labelledby="calibre-{section.id}">
				<div>
					<h2 id="calibre-{section.id}">{calibreName(lists, section.id)}</h2>
					{#if section.stock}
						<p class="muted">
							{summary(section.stock.rounds, section.stock.boxes)}
							{#if !discreet.on}
								· {formatMoney(section.stock.value_rappen)}
								{#if section.stock.boxes_without_price > 0}
									· {m.ammo_without_price({
										count: formatCount(section.stock.boxes_without_price)
									})}
								{/if}
							{/if}
							{#if section.stock.low}
								<LowBadge threshold={discreet.on ? undefined : section.stock.low_stock_rounds} />
							{/if}
						</p>
					{/if}
					<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolved, with a query -->
					<a
						class="link"
						href="{resolve('/lists')}?calibre={section.id}"
						aria-label={m.ammo_threshold_of({ calibre: calibreName(lists, section.id) })}
					>
						{m.ammo_threshold()}
					</a>
				</div>
				{#each section.products as type (type.id)}
					<div class="stack" role="group" aria-label={productName(type, lists)}>
						<div>
							<h3>
								<a class="link" href={resolve('/ammo/types/[id]', { id: type.id })}>
									{productName(type, lists)}
								</a>
							</h3>
							<p class="muted">{summary(type.rounds, type.boxes)}</p>
						</div>
						{#if boxes.some((b) => b.ammo_type_id === type.id)}
							<BoxRows boxes={boxes.filter((b) => b.ammo_type_id === type.id)} {oldest} />
						{/if}
					</div>
				{/each}
			</section>
		{/each}
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>
