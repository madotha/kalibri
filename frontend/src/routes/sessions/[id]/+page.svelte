<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import {
		api,
		type AmmoType,
		type Item,
		type Lists,
		type RangeSession,
		type SessionLine
	} from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import '#lib/ammo/ammo.css';
	import { failureHere } from '#lib/ammo/fail.ts';
	import { productName } from '#lib/ammo/view.ts';
	import { discreet } from '#lib/discreet.svelte.ts';
	import { itemName } from '#lib/items/view.ts';
	import { formatCount, formatDate, formatMoney } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { lastDeletedSession, lastSaved } from '#lib/sessions/saved.svelte.ts';
	import { placeName } from '#lib/sessions/view.ts';
	import { Button, DiscreetSwitch } from '#lib/ui/index.ts';

	/** One session: its lines with the boxes they took and what they cost; edit, or move to the trash. */
	const id = $derived(page.params.id ?? '');
	let session = $state<RangeSession | null>(null);
	let lists = $state<Lists | null>(null);
	let types = $state<AmmoType[]>([]);
	let weapons = $state<Item[]>([]);
	let message = $state('');
	let notice = $state('');
	let asking = $state(false);
	let busy = $state(false);

	async function load() {
		try {
			const [s, l, t, i] = await Promise.all([
				api.rangeSession(id),
				api.lists(),
				api.ammoTypes(),
				api.items({ kind: 'shooting', status: 'all' })
			]);
			[session, lists, types, weapons] = [s, l, t, i.items];
			message = '';
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure) message = failureMessage(failure);
		}
	}

	onMount(() => {
		notice = lastSaved.text ?? '';
		lastSaved.text = null;
		void load();
	});
	onPullRefresh(load);

	async function remove() {
		busy = true;
		try {
			await api.deleteRangeSession(id);
			lastDeletedSession.id = id;
			await goto(resolve('/sessions'));
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure) message = failureMessage(failure);
			asking = false;
		} finally {
			busy = false;
		}
	}

	function weaponOf(line: SessionLine): string {
		if (line.foreign_weapon) return line.foreign_weapon;
		if (!line.item_id) return m.ses_weapon_none();
		const item = weapons.find((w) => w.id === line.item_id);
		return item ? itemName(item, lists, discreet.on) : m.ses_weapon_trashed();
	}
	function ammoOf(line: SessionLine): string {
		if (line.foreign_ammo) {
			const calibre = lists?.calibres.find((c) => c.id === line.foreign_calibre_id)?.name;
			return [m.ses_ammo_foreign(), line.foreign_ammo, calibre].filter(Boolean).join(' · ');
		}
		const type = types.find((t) => t.id === line.ammo_type_id);
		return type ? productName(type, lists) : '';
	}
	const shotsOf = (line: SessionLine) => {
		const shots = m.ses_shots_of({ shots: formatCount(line.shots) });
		return line.approximate ? m.ses_approximately({ count: shots }) : shots;
	};
</script>

<main class="page ammo">
	<div class="top">
		<a href={resolve('/sessions')}>{m.ses_back()}</a>
		<DiscreetSwitch />
	</div>
	<h1 class="page-title">
		{session ? m.ses_name({ date: formatDate(session.date) }) : m.ses_title()}
	</h1>
	{#if notice}<p class="notice" role="status">{notice}</p>{/if}
	{#if message}<p class="message" role="alert">{message}</p>{/if}

	{#if session}
		{#if placeName(lists, session)}<p>{placeName(lists, session)}</p>{/if}
		{#if session.event_id}
			<p>
				<a class="link" href={resolve('/events/[id]', { id: session.event_id })}>
					{m.ev_to_event()}
				</a>
			</p>
		{/if}
		<ul>
			{#each session.lines as line, index (line.id)}
				<li>
					<section class="card" aria-label={m.ses_line({ number: String(index + 1) })}>
						<h2>{weaponOf(line)}</h2>
						<p>{ammoOf(line)}</p>
						<p>{shotsOf(line)}</p>
						{#if line.defective > 0}
							<p>
								{m.ses_defective_count({ count: formatCount(line.defective) })} ·
								{line.defect_cause ?? m.ses_defect_unknown()}
							</p>
						{/if}
						{#if line.boxes.length > 0}
							<p class="muted">
								{m.ses_boxes_taken()}:
								{line.boxes.map((b) => `#${b.box_no} (${formatCount(b.rounds)})`).join(', ')}
							</p>
						{/if}
						{#each line.boxes as taken (taken.box_id)}
							{#if taken.older_box_id}
								<p class="muted">
									<a class="link" href={resolve('/ammo/boxes/[id]', { id: taken.older_box_id })}>
										{m.ses_older_than({ number: `#${taken.box_no}` })}
									</a>
								</p>
							{/if}
						{/each}
						{#if line.unallocated > 0}
							<p class="warning">
								{m.ses_unallocated({ count: formatCount(line.unallocated) })}
							</p>
						{/if}
						{#if line.books_stock && !discreet.on}
							<p class="muted">
								{m.ses_cost()}: {formatMoney(line.cost_rappen)}
								{#if line.without_price}({m.ses_without_price()}){/if}
							</p>
						{/if}
						{#if line.note}<p class="muted">{line.note}</p>{/if}
					</section>
				</li>
			{/each}
		</ul>
		<p>
			<strong>
				{discreet.on
					? m.ses_total({ shots: formatCount(session.shots) })
					: m.ses_total_cost({
							shots: formatCount(session.shots),
							cost: formatMoney(session.cost_rappen)
						})}
				{#if session.defective > 0}
					· {m.ses_defective_count({ count: formatCount(session.defective) })}
				{/if}
			</strong>
		</p>
		{#if session.note}<p class="muted">{session.note}</p>{/if}
		{#if session.history}<p class="muted">{m.ses_history()}</p>{/if}

		{#if asking}
			<div class="warning" role="alert">
				<p>{m.ses_delete_confirm()}</p>
				<div class="actions">
					<Button variant="tinted" onclick={() => (asking = false)}>{m.action_cancel()}</Button>
					<Button variant="danger" disabled={busy} onclick={remove}>{m.ses_delete()}</Button>
				</div>
			</div>
		{:else}
			<div class="actions">
				<Button href={resolve('/sessions/[id]/edit', { id })}>{m.ses_edit()}</Button>
				<Button variant="danger" onclick={() => (asking = true)}>{m.ses_delete()}</Button>
			</div>
		{/if}
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>
