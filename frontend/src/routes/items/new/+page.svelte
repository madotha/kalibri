<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, failureOf, redirectFor, type Item, type Lists } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import ItemForm from '#lib/items/ItemForm.svelte';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';

	let { data } = $props();

	/**
	 * Inventar → "Neuer Gegenstand" (concept/flows.md 5.1); from a weapon's page "Neues Zubehör" with `?host=`, which
	 * goes back there.
	 */
	const host = page.url.searchParams.get('host') ?? '';
	const back = () => goto(host ? resolve('/items/[id]', { id: host }) : resolve('/items'));
	let lists = $state<Lists | null>(null);
	let weapons = $state<Item[]>([]);
	let message = $state('');
	let saved = $state<Item | null>(null);

	async function load() {
		try {
			const [all, found] = await Promise.all([api.lists(), api.items({ kind: 'shooting' })]);
			lists = all;
			weapons = found.items;
			message = '';
		} catch (caught) {
			const failure = failureOf(caught);
			const to = redirectFor(failure);
			if (to) await goto(resolve(to), { invalidateAll: true });
			else message = failureMessage(failure);
		}
	}

	onMount(load);
	// Only the lists: what is typed stays.
	onPullRefresh(load);

	async function onsaved(item: Item, next: boolean) {
		if (!next) {
			await goto(resolve('/items/[id]', { id: host || item.id }));
			return;
		}
		saved = item;
		await tick();
		document.getElementById('saved')?.focus();
	}
</script>

<main class="page">
	<p><a href={resolve('/items')}>{m.items_back_to_list()}</a></p>
	<h1 class="page-title">{m.items_new()}</h1>
	{#if saved}
		<p id="saved" class="notice" role="status" tabindex="-1">
			{m.items_saved_named({ name: saved.label || saved.model })}
			<a href={resolve('/items/[id]', { id: saved.id })}>{m.items_open()}</a>
		</p>
	{/if}
	{#if message}<p class="message" role="alert">{message}</p>{/if}
	{#if lists && data.me}
		<ItemForm
			{lists}
			item={null}
			userId={data.me.id}
			{weapons}
			{host}
			reload={load}
			{onsaved}
			oncancel={back}
		/>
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
	.notice {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0 var(--space-3);
		margin-bottom: var(--space-4);
		color: var(--ok);
	}
	.message {
		margin-bottom: var(--space-3);
		color: var(--danger);
	}
</style>
