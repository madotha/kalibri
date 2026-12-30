<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import {
		api,
		type AmmoBox,
		type AmmoType,
		type Item,
		type Lists,
		type Me,
		type RangeSession,
		type SessionSummary
	} from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import '#lib/ammo/ammo.css';
	import { failureHere } from '#lib/ammo/fail.ts';
	import { discreet } from '#lib/discreet.svelte.ts';
	import { formatCount, formatMoney } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { DiscreetSwitch } from '#lib/ui/index.ts';
	import { desk } from './desk.ts';
	import { lastSaved } from './saved.svelte.ts';
	import SessionForm from './SessionForm.svelte';
	import { lineCount } from './view.ts';

	interface Props {
		me: Me | null;
		/** The session to edit; null for a new one. */
		id: string | null;
	}

	let { me, id }: Props = $props();

	/**
	 * Loads what the session form picks from. Without a connection it says that the draft is kept and tries again when
	 * the connection is back. Pulling down loads the lists, weapons and stock again; what is typed stays, and the
	 * edited session is read only once (its version guards the save).
	 */
	let lists = $state<Lists | null>(null);
	let weapons = $state<Item[]>([]);
	let types = $state<AmmoType[]>([]);
	let boxes = $state<AmmoBox[]>([]);
	let sessions = $state<SessionSummary[]>([]);
	let session = $state<RangeSession | null>(null);
	let ready = $state(false);
	let message = $state('');
	let offline = $state(false);

	let asked = 0;
	async function load() {
		const mine = ++asked;
		try {
			const [l, i, t, b, s, edited] = await Promise.all([
				api.lists(),
				api.items({ kind: 'shooting' }),
				api.ammoTypes(),
				// An edited session may get rounds back from a box that is empty now.
				api.ammoBoxes(id ? { state: 'all' } : {}),
				api.rangeSessions(),
				id && session === null ? api.rangeSession(id) : null
			]);
			if (mine !== asked) return;
			[lists, weapons, types, boxes, sessions] = [l, i.items, t, b, s];
			if (edited) session = edited;
			ready = true;
			message = '';
			offline = false;
		} catch (caught) {
			const failure = await failureHere(caught);
			if (!failure || mine !== asked) return;
			offline = failure.kind === 'network';
			message = offline ? m.ses_offline() : failureMessage(failure);
		}
	}

	onMount(() => void load());
	onPullRefresh(load);

	const back = () => (id ? goto(resolve('/sessions/[id]', { id })) : goto(resolve('/sessions')));

	/** What the last "save and next session" booked. */
	let booked = $state('');

	async function saved(done: RangeSession, next: boolean) {
		const said = {
			lines: lineCount(done.lines.length),
			shots: formatCount(done.shots)
		};
		const text = discreet.on
			? m.ses_saved_hidden(said)
			: m.ses_saved({ ...said, cost: formatMoney(done.cost_rappen) });
		if (next) {
			booked = text;
			// The stock and the last used have changed.
			await load();
			return;
		}
		lastSaved.text = text;
		await goto(resolve('/sessions/[id]', { id: done.id }));
	}
</script>

<svelte:window ononline={() => offline && load()} />

<main class={['page', 'ammo', desk.current && 'wide']}>
	<div class="top">
		{#if id}
			<a href={resolve('/sessions/[id]', { id })}>{m.action_back()}</a>
		{:else}
			<a href={resolve('/sessions')}>{m.ses_back()}</a>
		{/if}
		<DiscreetSwitch />
	</div>
	<h1 class="page-title">{id ? m.ses_edit() : m.ses_new()}</h1>
	{#if message}<p class="message" role="alert">{message}</p>{/if}
	{#if booked}<p class="notice" role="status">{booked}</p>{/if}
	{#if ready && lists && me}
		<SessionForm
			{lists}
			{weapons}
			{types}
			{boxes}
			{sessions}
			{session}
			userId={me.id}
			reload={load}
			onsaved={saved}
			oncancel={back}
		/>
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>
