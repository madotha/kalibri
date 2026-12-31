<script lang="ts">
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { api, type Event, type Item, type Lists, type Me } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import '#lib/ammo/ammo.css';
	import { failureHere } from '#lib/ammo/fail.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { desk } from '#lib/sessions/desk.ts';
	import { DiscreetSwitch } from '#lib/ui/index.ts';
	import Editor from './Editor.svelte';
	import './events.css';
	import Final from './Final.svelte';

	let { me, id }: { me: Me | null; id: string } = $props();

	let event = $state<Event | null>(null);
	let lists = $state<Lists | null>(null);
	let weapons = $state<Item[]>([]);
	let suggestions = $state<string[]>([]);
	let message = $state('');

	let asked = 0;
	async function load() {
		const mine = ++asked;
		try {
			const [e, l, i, n] = await Promise.all([
				api.event(id),
				api.lists(),
				api.items({ kind: 'shooting', status: 'all' }),
				api.participantNames()
			]);
			if (mine !== asked) return;
			[event, lists, weapons, suggestions] = [e, l, i.items, n];
			message = '';
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure && mine === asked) message = failureMessage(failure);
		}
	}

	onMount(() => void load());
	onPullRefresh(load);
</script>

<main class={['page', 'ammo', 'events', desk.current && 'wide']}>
	<div class="top">
		<a href={resolve('/events')}>{m.ev_back()}</a>
		<DiscreetSwitch />
	</div>
	<h1 class="page-title">{event?.name ?? m.ev_title()}</h1>
	{#if message}<p class="message" role="alert">{message}</p>{/if}
	{#if event && lists && me}
		{#if event.status === 'final'}
			<Final {event} {lists} onupdated={(next) => (event = next)} reload={load} />
		{:else}
			<Editor
				{event}
				{lists}
				{weapons}
				{suggestions}
				userId={me.id}
				onupdated={(next) => (event = next)}
				reload={load}
			/>
		{/if}
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>
