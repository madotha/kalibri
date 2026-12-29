<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, type AmmoType, type Lists } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import '#lib/ammo/ammo.css';
	import { failureHere } from '#lib/ammo/fail.ts';
	import PurchaseForm from '#lib/ammo/PurchaseForm.svelte';
	import { lastVendor } from '#lib/ammo/view.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';

	let { data } = $props();

	const product = page.url.searchParams.get('type') ?? '';
	let lists = $state<Lists | null>(null);
	let types = $state<AmmoType[]>([]);
	/** Only for the start of the form. */
	let vendor = $state<string | null>(null);
	let message = $state('');

	async function load() {
		try {
			const [all, found, boxes] = await Promise.all([
				api.lists(),
				api.ammoTypes(),
				vendor === null ? api.ammoBoxes({ state: 'all' }) : null
			]);
			[lists, types] = [all, found];
			if (boxes) vendor = lastVendor(boxes);
			message = '';
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure) message = failureMessage(failure);
		}
	}

	onMount(load);
	// Only the lists and products: what is typed stays.
	onPullRefresh(load);
</script>

<main class="page ammo">
	<div class="top"><a href={resolve('/ammo')}>{m.ammo_back()}</a></div>
	<h1 class="page-title">{m.ammo_buy()}</h1>
	{#if message}<p class="message" role="alert">{message}</p>{/if}
	{#if lists && vendor !== null && data.me}
		<PurchaseForm
			{lists}
			{types}
			userId={data.me.id}
			{vendor}
			{product}
			reload={load}
			onsaved={(id) => goto(resolve('/ammo/purchases/[id]', { id }))}
			oncancel={() => goto(resolve('/ammo'))}
		/>
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>
