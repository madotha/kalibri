<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, type AmmoType, type Lists } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import '#lib/ammo/ammo.css';
	import CountForm from '#lib/ammo/CountForm.svelte';
	import { failureHere } from '#lib/ammo/fail.ts';
	import { calibreName, productName } from '#lib/ammo/view.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';

	let { data } = $props();

	/** "Inventur" (concept/flows.md 5.5): what is really in the boxes of one product. */
	const id = page.params.id ?? '';
	let type = $state<AmmoType | null>(null);
	let lists = $state<Lists | null>(null);
	let message = $state('');

	async function load() {
		try {
			const [found, all] = await Promise.all([api.ammoType(id), api.lists()]);
			[type, lists] = [found, all];
			message = '';
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure) message = failureMessage(failure);
		}
	}

	onMount(load);
	onPullRefresh(load);
	const back = () => goto(resolve('/ammo/types/[id]', { id }));
</script>

<main class="page ammo">
	<div class="top">
		<a href={resolve('/ammo/types/[id]', { id })}>{m.ammo_back_to_product()}</a>
	</div>
	<h1 class="page-title">{m.ammo_count()}</h1>
	{#if message}<p class="message" role="alert">{message}</p>{/if}
	{#if type && lists && data.me}
		<p class="part">{productName(type, lists)} · {calibreName(lists, type.calibre_id)}</p>
		<CountForm typeId={type.id} userId={data.me.id} ondone={back} oncancel={back} />
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>
