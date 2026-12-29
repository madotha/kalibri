<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, failureOf, redirectFor, type Item, type Lists } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import ItemForm from '#lib/items/ItemForm.svelte';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';

	let { data } = $props();

	/** "Bearbeiten": the whole item with its version; a change made meanwhile elsewhere is never overwritten silently. */
	const id = $derived(page.params.id ?? '');
	let item = $state<Item | null>(null);
	let lists = $state<Lists | null>(null);
	let message = $state('');

	async function failed(caught: unknown) {
		const failure = failureOf(caught);
		const to = redirectFor(failure);
		if (to) await goto(resolve(to), { invalidateAll: true });
		else message = failureMessage(failure);
	}

	async function loadLists() {
		try {
			lists = await api.lists();
		} catch (caught) {
			await failed(caught);
		}
	}

	onMount(async () => {
		try {
			[item, lists] = await Promise.all([api.item(id), api.lists()]);
		} catch (caught) {
			await failed(caught);
		}
	});
	// Only the lists: the item is read once, so what is typed stays; its version guards the save.
	onPullRefresh(loadLists);

	const back = () => goto(resolve('/items/[id]', { id }));
</script>

<main class="page">
	<p><a href={resolve('/items/[id]', { id })}>{m.action_back()}</a></p>
	<h1 class="page-title">{m.items_edit_title()}</h1>
	{#if message}<p class="message" role="alert">{message}</p>{/if}
	{#if item && lists && data.me}
		{#key item.id}
			<ItemForm
				{lists}
				{item}
				userId={data.me.id}
				reload={loadLists}
				onsaved={back}
				oncancel={back}
			/>
		{/key}
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>

<style>
	a {
		display: inline-flex;
		align-items: center;
		min-height: var(--tap);
		color: var(--primary);
	}
	h1 {
		margin-bottom: var(--space-4);
	}
	.message {
		margin-bottom: var(--space-3);
		color: var(--danger);
	}
</style>
