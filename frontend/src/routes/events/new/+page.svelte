<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import NewEvent from '#lib/events/NewEvent.svelte';
	import { api, type Lists } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import '#lib/ammo/ammo.css';
	import { failureHere } from '#lib/ammo/fail.ts';
	import '#lib/events/events.css';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';

	let { data } = $props();

	let lists = $state<Lists | null>(null);
	let suggestions = $state<string[]>([]);
	let message = $state('');

	let asked = 0;
	async function load() {
		const mine = ++asked;
		try {
			const [l, n] = await Promise.all([api.lists(), api.participantNames()]);
			if (mine !== asked) return;
			[lists, suggestions] = [l, n];
			message = '';
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure && mine === asked) message = failureMessage(failure);
		}
	}

	onMount(() => void load());
	onPullRefresh(load);
</script>

<main class="page ammo events">
	<div class="top"><a href={resolve('/events')}>{m.ev_back()}</a></div>
	<h1 class="page-title">{m.ev_new()}</h1>
	{#if message}<p class="message" role="alert">{message}</p>{/if}
	{#if lists && data.me}
		<NewEvent
			{lists}
			{suggestions}
			userId={data.me.id}
			reload={load}
			oncreated={(id) => goto(resolve('/events/[id]', { id }))}
		/>
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>
