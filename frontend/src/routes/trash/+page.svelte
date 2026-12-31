<script lang="ts">
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import {
		api,
		failureOf,
		type AmmoBox,
		type AmmoType,
		type EventSummary,
		type Item,
		type Lists,
		type SessionSummary,
		type Trash
	} from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import { failureHere } from '#lib/ammo/fail.ts';
	import { productName } from '#lib/ammo/view.ts';
	import { discreet } from '#lib/discreet.svelte.ts';
	import { itemName } from '#lib/items/view.ts';
	import { dayOf, formatCount, formatDate } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { lineCount, sessionName } from '#lib/sessions/view.ts';
	import { withStepUp } from '#lib/step-up.svelte.ts';
	import { Button, DiscreetSwitch } from '#lib/ui/index.ts';

	/**
	 * Mehr → Papierkorb (concept/flows.md 5.2, data-model.md 9): the items, ammunition boxes, sessions and events deleted in the last 30
	 * days, the last deleted first. Each can be restored, or deleted for good after asking; so can everything at once.
	 * Deleting for good asks for a step-up when the last full sign-in is older than 10 minutes (withStepUp) and is
	 * audited. The page keeps nothing typed, so a pull loads it again as it is.
	 */
	let trash = $state<Trash | null>(null);
	let lists = $state<Lists | null>(null);
	let types = $state<AmmoType[]>([]);
	let message = $state('');
	let notice = $state('');
	let busy = $state(false);
	/** What is about to be deleted for good, waiting for the second tap. */
	let asking = $state<{
		kind: 'item' | 'box' | 'session' | 'event' | 'all';
		id: string;
		name: string;
	} | null>(null);

	let asked = 0;
	async function load() {
		const mine = ++asked;
		try {
			const [t, l, a] = await Promise.all([api.trash(), api.lists(), api.ammoTypes()]);
			if (mine !== asked) return;
			[trash, lists, types] = [t, l, a];
			message = '';
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure && mine === asked) message = failureMessage(failure);
		}
	}
	onMount(() => void load());
	onPullRefresh(load);

	const nameOfItem = (item: Item) => itemName(item, lists, discreet.on);
	function nameOfBox(box: AmmoBox): string {
		const type = types.find((t) => t.id === box.ammo_type_id);
		const product = type ? productName(type, lists) : '';
		return m.trash_box_name({ product, number: `#${box.box_no}` });
	}
	const nameOfSession = (session: SessionSummary) =>
		m.ses_name({ date: sessionName(lists, session) });
	const deletedOn = (at: string | null | undefined) =>
		at ? m.trash_deleted_on({ date: formatDate(dayOf(at)) }) : '';

	async function act(action: () => Promise<unknown>, done: string) {
		busy = true;
		message = '';
		notice = '';
		try {
			await action();
			notice = done;
			asking = null;
			await load();
		} catch (caught) {
			// A cancelled step-up says nothing new; the question stays open.
			if (failureOf(caught).kind === 'step_up_required') return;
			const failure = await failureHere(caught);
			if (failure) message = failureMessage(failure);
			asking = null;
			await load();
		} finally {
			busy = false;
		}
	}

	const restoreItem = (item: Item) => act(() => api.restoreItem(item.id), m.items_restored());
	const restoreBox = (box: AmmoBox) => act(() => api.restoreAmmoBox(box.id), m.items_restored());
	const restoreSession = (session: SessionSummary) =>
		act(() => api.restoreRangeSession(session.id), m.ses_restored());
	const nameOfEvent = (event: EventSummary) =>
		m.trash_event_name({ name: event.name, date: formatDate(event.date) });
	const restoreEvent = (event: EventSummary) =>
		act(() => api.restoreEvent(event.id), m.items_restored());
	function deleteForGood() {
		const what = asking;
		if (!what) return;
		const run: () => Promise<unknown> =
			what.kind === 'item'
				? () => api.deleteTrashedItem(what.id)
				: what.kind === 'box'
					? () => api.deleteTrashedBox(what.id)
					: what.kind === 'session'
						? () => api.deleteTrashedSession(what.id)
						: what.kind === 'event'
							? () => api.deleteTrashedEvent(what.id)
							: () => api.emptyTrash();
		void act(() => withStepUp(run), what.kind === 'all' ? m.trash_emptied() : m.trash_deleted());
	}

	const empty = $derived(
		trash !== null &&
			trash.items.length + trash.boxes.length + trash.sessions.length + trash.events.length === 0
	);
</script>

<main class="page">
	<header>
		<p><a href={resolve('/')}>{m.action_back()}</a></p>
		<DiscreetSwitch />
	</header>
	<h1 class="page-title">{m.trash_title()}</h1>
	<p class="muted">{m.trash_intro()}</p>

	{#if notice}<p class="notice" role="status">{notice}</p>{/if}
	{#if message}<p class="message" role="alert">{message}</p>{/if}

	{#if asking}
		<div class="warning" role="alert">
			<p>
				{asking.kind === 'all'
					? m.trash_empty_confirm({
							items: formatCount(trash?.items.length ?? 0),
							boxes: formatCount(trash?.boxes.length ?? 0),
							sessions: formatCount(trash?.sessions.length ?? 0),
							events: formatCount(trash?.events.length ?? 0)
						})
					: m.trash_delete_confirm({ name: asking.name })}
			</p>
			<div class="actions">
				<Button variant="tinted" onclick={() => (asking = null)}>{m.action_cancel()}</Button>
				<Button variant="danger" disabled={busy} onclick={deleteForGood}>
					{asking.kind === 'all' ? m.trash_empty_all() : m.trash_delete()}
				</Button>
			</div>
		</div>
	{/if}

	{#if trash}
		{#if empty}
			<p class="muted">{m.trash_empty()}</p>
		{/if}
		{#if trash.items.length > 0}
			<section aria-labelledby="trash-items">
				<h2 id="trash-items">{m.trash_items()}</h2>
				<ul>
					{#each trash.items as item (item.id)}
						<li>
							<div>
								<p class="name">{nameOfItem(item)}</p>
								<p class="muted">{deletedOn(item.deleted_at)}</p>
							</div>
							<div class="actions">
								<Button
									variant="tinted"
									disabled={busy}
									aria-label={m.trash_restore_named({ name: nameOfItem(item) })}
									onclick={() => restoreItem(item)}
								>
									{m.trash_restore()}
								</Button>
								<Button
									variant="danger"
									disabled={busy}
									aria-label={m.trash_delete_named({ name: nameOfItem(item) })}
									onclick={() => (asking = { kind: 'item', id: item.id, name: nameOfItem(item) })}
								>
									{m.trash_delete()}
								</Button>
							</div>
						</li>
					{/each}
				</ul>
			</section>
		{/if}
		{#if trash.boxes.length > 0}
			<section aria-labelledby="trash-boxes">
				<h2 id="trash-boxes">{m.trash_boxes()}</h2>
				<ul>
					{#each trash.boxes as box (box.id)}
						<li>
							<div>
								<p class="name">{nameOfBox(box)}</p>
								<p class="muted">{deletedOn(box.deleted_at)}</p>
							</div>
							<div class="actions">
								<Button
									variant="tinted"
									disabled={busy}
									aria-label={m.trash_restore_named({ name: nameOfBox(box) })}
									onclick={() => restoreBox(box)}
								>
									{m.trash_restore()}
								</Button>
								<Button
									variant="danger"
									disabled={busy}
									aria-label={m.trash_delete_named({ name: nameOfBox(box) })}
									onclick={() => (asking = { kind: 'box', id: box.id, name: nameOfBox(box) })}
								>
									{m.trash_delete()}
								</Button>
							</div>
						</li>
					{/each}
				</ul>
			</section>
		{/if}
		{#if trash.sessions.length > 0}
			<section aria-labelledby="trash-sessions">
				<h2 id="trash-sessions">{m.trash_sessions()}</h2>
				<ul>
					{#each trash.sessions as session (session.id)}
						<li>
							<div>
								<p class="name">{nameOfSession(session)}</p>
								<p class="muted">
									{m.ses_summary({
										lines: lineCount(session.lines),
										shots: formatCount(session.shots)
									})}
								</p>
								<p class="muted">{deletedOn(session.deleted_at)}</p>
							</div>
							<div class="actions">
								<Button
									variant="tinted"
									disabled={busy}
									aria-label={m.trash_restore_named({ name: nameOfSession(session) })}
									onclick={() => restoreSession(session)}
								>
									{m.trash_restore()}
								</Button>
								<Button
									variant="danger"
									disabled={busy}
									aria-label={m.trash_delete_named({ name: nameOfSession(session) })}
									onclick={() =>
										(asking = { kind: 'session', id: session.id, name: nameOfSession(session) })}
								>
									{m.trash_delete()}
								</Button>
							</div>
						</li>
					{/each}
				</ul>
			</section>
		{/if}
		{#if trash.events.length > 0}
			<section aria-labelledby="trash-events">
				<h2 id="trash-events">{m.trash_events()}</h2>
				<ul>
					{#each trash.events as event (event.id)}
						<li>
							<div>
								<p class="name">{nameOfEvent(event)}</p>
								<p class="muted">{deletedOn(event.deleted_at)}</p>
							</div>
							<div class="actions">
								<Button
									variant="tinted"
									disabled={busy}
									aria-label={m.trash_restore_named({ name: nameOfEvent(event) })}
									onclick={() => restoreEvent(event)}
								>
									{m.trash_restore()}
								</Button>
								<Button
									variant="danger"
									disabled={busy}
									aria-label={m.trash_delete_named({ name: nameOfEvent(event) })}
									onclick={() =>
										(asking = { kind: 'event', id: event.id, name: nameOfEvent(event) })}
								>
									{m.trash_delete()}
								</Button>
							</div>
						</li>
					{/each}
				</ul>
			</section>
		{/if}
		{#if !empty && !asking}
			<Button
				variant="danger"
				disabled={busy}
				onclick={() => (asking = { kind: 'all', id: '', name: '' })}
			>
				{m.trash_empty_all()}
			</Button>
		{/if}
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>

<style>
	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		margin-bottom: var(--space-2);
	}
	header a {
		display: inline-flex;
		align-items: center;
		min-height: var(--tap);
		color: var(--primary);
	}
	.muted {
		color: var(--muted);
	}
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin: var(--space-4) 0;
	}
	h2 {
		font-size: var(--text-body);
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding-bottom: var(--space-3);
		border-bottom: 1px solid var(--border);
	}
	.name {
		font-weight: 600;
		overflow-wrap: anywhere;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.warning {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin: var(--space-3) 0;
		padding: var(--space-3);
		border-radius: var(--radius-control);
		background: var(--warn-bg);
		color: var(--warn);
	}
	.notice {
		color: var(--ok);
	}
	.message {
		color: var(--danger);
	}
</style>
