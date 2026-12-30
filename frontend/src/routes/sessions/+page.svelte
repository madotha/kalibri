<script lang="ts">
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { api, type Item, type Lists, type SessionSummary } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import '#lib/ammo/ammo.css';
	import { failureHere } from '#lib/ammo/fail.ts';
	import { discreet } from '#lib/discreet.svelte.ts';
	import { itemName } from '#lib/items/view.ts';
	import { formatCount } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { lastDeletedSession, lastSaved } from '#lib/sessions/saved.svelte.ts';
	import { lineCount, sessionName } from '#lib/sessions/view.ts';
	import { Button, DiscreetSwitch } from '#lib/ui/index.ts';

	/** Schiessen: the saved sessions, newest first (concept/flows.md 3). */
	let sessions = $state<SessionSummary[] | null>(null);
	let lists = $state<Lists | null>(null);
	let weapons = $state<Item[]>([]);
	let message = $state('');
	let notice = $state('');
	/** The session that was just put in the trash from its page: "Rückgängig" brings it back. */
	let deleted = $state<string | null>(null);

	let asked = 0;
	async function load() {
		const mine = ++asked;
		try {
			const [s, l, i] = await Promise.all([
				api.rangeSessions(),
				api.lists(),
				api.items({ kind: 'shooting', status: 'all' })
			]);
			if (mine !== asked) return;
			[sessions, lists, weapons] = [s, l, i.items];
			message = '';
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure && mine === asked) message = failureMessage(failure);
		}
	}

	onMount(() => {
		deleted = lastDeletedSession.id;
		lastDeletedSession.id = null;
		lastSaved.text = null;
		void load();
	});
	onPullRefresh(load);

	async function undo() {
		const id = deleted;
		if (!id) return;
		try {
			await api.restoreRangeSession(id);
			deleted = null;
			notice = m.ses_restored();
			await load();
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure) message = failureMessage(failure);
		}
	}

	const weaponsOf = (session: SessionSummary) =>
		session.item_ids
			.map((id) => weapons.find((w) => w.id === id))
			.filter((w) => w !== undefined)
			.map((w) => itemName(w, lists, discreet.on))
			.join(', ');
</script>

<main class="page ammo">
	<div class="top">
		<a href={resolve('/')}>{m.action_back()}</a>
		<DiscreetSwitch />
	</div>
	<h1 class="page-title">{m.ses_title()}</h1>
	{#if deleted}
		<div class="actions">
			<p class="notice" role="status">{m.ses_deleted()}</p>
			<Button variant="tinted" onclick={undo}>{m.ses_undo()}</Button>
		</div>
	{/if}
	{#if notice}<p class="notice" role="status">{notice}</p>{/if}
	{#if message}<p class="message" role="alert">{message}</p>{/if}
	<div class="part actions">
		<Button size="large" href={resolve('/sessions/new')}>{m.ses_new()}</Button>
	</div>

	{#if sessions}
		{#if sessions.length === 0}
			<p class="muted">{m.ses_none()}</p>
		{:else}
			<ul class="card rows">
				{#each sessions as session (session.id)}
					<li>
						<a class="row" href={resolve('/sessions/[id]', { id: session.id })}>
							<span class="main">{sessionName(lists, session)}</span>
							<span class="muted">
								{m.ses_summary({
									lines: lineCount(session.lines),
									shots: formatCount(session.shots)
								})}
								{#if session.defective > 0}
									· {m.ses_defective_count({ count: formatCount(session.defective) })}
								{/if}
							</span>
							{#if weaponsOf(session)}<span class="muted">{weaponsOf(session)}</span>{/if}
							{#if session.unallocated > 0}
								<span class="badge low">
									{m.ses_unallocated({ count: formatCount(session.unallocated) })}
								</span>
							{/if}
						</a>
					</li>
				{/each}
			</ul>
		{/if}
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>
