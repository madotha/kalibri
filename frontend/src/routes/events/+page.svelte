<script lang="ts">
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { api, type EventSummary, type Lists } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import '#lib/ammo/ammo.css';
	import { failureHere } from '#lib/ammo/fail.ts';
	import '#lib/events/events.css';
	import { eventPlace, paidText } from '#lib/events/view.ts';
	import { formatCount, formatDate } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { Button, DiscreetSwitch } from '#lib/ui/index.ts';

	/** Anlässe: newest first, with their state and what is still unpaid (concept/flows.md 4). */
	let events = $state<EventSummary[] | null>(null);
	let lists = $state<Lists | null>(null);
	let message = $state('');

	let asked = 0;
	async function load() {
		const mine = ++asked;
		try {
			const [e, l] = await Promise.all([api.events(), api.lists()]);
			if (mine !== asked) return;
			[events, lists] = [e, l];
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
	<div class="top">
		<a href={resolve('/')}>{m.action_back()}</a>
		<DiscreetSwitch />
	</div>
	<h1 class="page-title">{m.ev_title()}</h1>
	{#if message}<p class="message" role="alert">{message}</p>{/if}
	<div class="part actions">
		<Button size="large" href={resolve('/events/new')}>{m.ev_new()}</Button>
	</div>
	{#if events}
		{#if events.length === 0}
			<p class="muted">{m.ev_none()}</p>
		{:else}
			<ul class="card rows">
				{#each events as event (event.id)}
					<li>
						<a class="row" href={resolve('/events/[id]', { id: event.id })}>
							<span class="main">{event.name}</span>
							<span class="muted">
								{[formatDate(event.date), eventPlace(lists, event)].filter(Boolean).join(' · ')}
							</span>
							<span class="muted">
								{m.ev_summary({
									people: formatCount(event.participants),
									shots: formatCount(event.shots)
								})}
							</span>
							<span class="badge">{paidText(event)}</span>
						</a>
					</li>
				{/each}
			</ul>
		{/if}
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>
