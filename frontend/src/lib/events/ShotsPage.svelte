<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import {
		api,
		type AmmoBox,
		type AmmoType,
		type Event,
		type Item,
		type Lists,
		type Me,
		type RangeSession,
		type SessionSummary
	} from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import '#lib/ammo/ammo.css';
	import { failureHere } from '#lib/ammo/fail.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { desk } from '#lib/sessions/desk.ts';
	import { DiscreetSwitch } from '#lib/ui/index.ts';
	import './events.css';
	import ShotsForm from './ShotsForm.svelte';

	let {
		me,
		id,
		session: sessionId
	}: { me: Me | null; id: string; session: string | null } = $props();

	/**
	 * "Schiessen erfassen" of an event: what the form picks from. Pulling down loads it again; what is typed stays,
	 * and the edited session is read only once (its version guards the save).
	 */
	let event = $state<Event | null>(null);
	let lists = $state<Lists | null>(null);
	let weapons = $state<Item[]>([]);
	let types = $state<AmmoType[]>([]);
	let boxes = $state<AmmoBox[]>([]);
	let sessions = $state<SessionSummary[]>([]);
	let session = $state<RangeSession | null>(null);
	let ready = $state(false);
	let message = $state('');

	let asked = 0;
	async function load() {
		const mine = ++asked;
		try {
			const [e, l, i, t, b, s, edited] = await Promise.all([
				api.event(id),
				api.lists(),
				api.items({ kind: 'shooting' }),
				api.ammoTypes(),
				// An edited session may get rounds back from a box that is empty now.
				api.ammoBoxes(sessionId ? { state: 'all' } : {}),
				api.rangeSessions(),
				sessionId && session === null ? api.rangeSession(sessionId) : null
			]);
			if (mine !== asked) return;
			if (e.status === 'final') return void (await goto(resolve('/events/[id]', { id })));
			[event, lists, weapons, types, boxes, sessions] = [e, l, i.items, t, b, s];
			if (edited) session = edited;
			ready = true;
			message = '';
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure && mine === asked) message = failureMessage(failure);
		}
	}

	onMount(() => void load());
	onPullRefresh(load);

	const back = () => goto(resolve('/events/[id]', { id }));
</script>

<main class={['page', 'ammo', 'events', desk.current && 'wide']}>
	<div class="top">
		<a href={resolve('/events/[id]', { id })}>{m.ev_back_to_event()}</a>
		<DiscreetSwitch />
	</div>
	<h1 class="page-title">{event ? m.ev_shots_title({ name: event.name }) : m.ses_new()}</h1>
	{#if message}<p class="message" role="alert">{message}</p>{/if}
	{#if ready && event && lists && me}
		<ShotsForm
			{event}
			{lists}
			{weapons}
			{types}
			{boxes}
			{sessions}
			{session}
			userId={me.id}
			reload={load}
			onsaved={back}
		/>
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>
