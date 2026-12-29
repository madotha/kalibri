<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, type AmmoType, type Lists, type PurchaseDetail } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import '#lib/ammo/ammo.css';
	import BoxFix from '#lib/ammo/BoxFix.svelte';
	import { failureHere } from '#lib/ammo/fail.ts';
	import { calibreName, productName, remainingOf } from '#lib/ammo/view.ts';
	import { discreet, HIDDEN } from '#lib/discreet.svelte.ts';
	import { formatCount, formatDate, formatMoney } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { Button, DiscreetSwitch } from '#lib/ui/index.ts';

	let { data } = $props();

	/** The result screen of a purchase (concept/flows.md 2, step 6): the numbers to write on the boxes, in large type. */
	const id = page.params.id ?? '';
	let detail = $state<PurchaseDetail | null>(null);
	let types = $state<AmmoType[]>([]);
	let lists = $state<Lists | null>(null);
	let message = $state('');
	let fixing = $state<string | null>(null);

	async function load() {
		try {
			const [purchase, products, all] = await Promise.all([
				api.purchase(id),
				api.ammoTypes(),
				api.lists()
			]);
			[detail, types, lists] = [purchase, products, all];
			message = '';
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure) message = failureMessage(failure);
		}
	}

	onMount(load);
	onPullRefresh(load);

	const groups = $derived(
		types
			.map((type) => ({
				type,
				boxes: detail?.boxes.filter((box) => box.ammo_type_id === type.id) ?? []
			}))
			.filter((group) => group.boxes.length > 0)
	);
	const fixed = $derived(detail?.boxes.find((box) => box.id === fixing));

	async function close(boxId: string) {
		fixing = null;
		await tick();
		document.getElementById(`box-${boxId}`)?.focus();
	}
</script>

<main class="page ammo">
	<div class="top">
		<a href={resolve('/ammo')}>{m.ammo_back()}</a>
		<DiscreetSwitch />
	</div>
	<h1 class="page-title">{m.ammo_purchase_title()}</h1>
	{#if message}<p class="message" role="alert">{message}</p>{/if}
	{#if detail && lists}
		<div class="part">
			<p>{m.ammo_write_numbers()}</p>
			<p class="muted">
				{formatDate(detail.purchase.date)} ·
				{discreet.on ? HIDDEN : formatMoney(detail.boxes_rappen)}
				{#if detail.boxes_without_price > 0}
					· {m.ammo_without_price({ count: formatCount(detail.boxes_without_price) })}
				{/if}
			</p>
		</div>
		{#each groups as group (group.type.id)}
			<section aria-labelledby="type-{group.type.id}">
				<h2 id="type-{group.type.id}">
					{productName(group.type, lists)} · {calibreName(lists, group.type.calibre_id)}
				</h2>
				<ul class="numbers">
					{#each group.boxes as box (box.id)}
						<li>
							<button
								type="button"
								id="box-{box.id}"
								aria-expanded={fixing === box.id}
								onclick={() => (fixing = fixing === box.id ? null : box.id)}
							>
								<span class="number">#{box.box_no}</span>
								<span class="muted">{remainingOf(box)}</span>
							</button>
						</li>
					{/each}
				</ul>
				{#if fixed && data.me && fixed.ammo_type_id === group.type.id}
					{#key fixed.id}
						<BoxFix
							box={fixed}
							userId={data.me.id}
							ondone={async () => {
								const done = fixed.id;
								await load();
								await close(done);
							}}
							oncancel={() => close(fixed.id)}
						/>
					{/key}
				{/if}
			</section>
		{/each}
		<div class="actions">
			<Button href={resolve('/ammo')}>{m.ammo_done()}</Button>
			<Button variant="tinted" href={resolve('/ammo/purchase')}>{m.ammo_buy_more()}</Button>
		</div>
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>

<style>
	.numbers {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(6.5rem, 1fr));
		gap: var(--space-2);
	}
	button {
		display: flex;
		flex-direction: column;
		align-items: center;
		width: 100%;
		min-height: var(--tap);
		padding: var(--space-2);
		border: 1px solid var(--border);
		border-radius: var(--radius-control);
		background: var(--surface);
		cursor: pointer;
	}
	button[aria-expanded='true'] {
		border-color: var(--primary);
		background: var(--tint);
	}
	.number {
		font-size: calc(var(--text-title) * 1.4);
		font-weight: 700;
		font-variant-numeric: tabular-nums;
	}
</style>
