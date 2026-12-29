<script lang="ts">
	import { tick, untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, type AmmoType, type BoxDetail, type Lists } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import '#lib/ammo/ammo.css';
	import BoxForm from '#lib/ammo/BoxForm.svelte';
	import { lastDeletedBox } from '#lib/ammo/deleted.svelte.ts';
	import { failureHere } from '#lib/ammo/fail.ts';
	import MovementForm from '#lib/ammo/MovementForm.svelte';
	import { calibreName, productName, reasonLabel, remainingOf } from '#lib/ammo/view.ts';
	import { discreet, HIDDEN } from '#lib/discreet.svelte.ts';
	import { formatCount, formatDate, formatMoney, formatPerRound } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { Button, DiscreetSwitch } from '#lib/ui/index.ts';

	let { data } = $props();

	/** One box: its values, its ledger, booking rounds out, editing and the trash. */
	const id = $derived(page.params.id ?? '');
	let detail = $state<BoxDetail | null>(null);
	let type = $state<AmmoType | null>(null);
	let lists = $state<Lists | null>(null);
	let message = $state('');
	let notice = $state('');
	let open = $state<'book' | 'edit' | 'delete' | null>(null);
	let busy = $state(false);

	async function failed(caught: unknown) {
		const failure = await failureHere(caught);
		if (failure) message = failureMessage(failure);
	}

	async function load(which: string = id) {
		try {
			const [found, all] = await Promise.all([api.ammoBox(which), api.lists()]);
			const product = await api.ammoType(found.box.ammo_type_id);
			if (which !== id) return;
			[detail, lists, type] = [found, all, product];
			message = '';
		} catch (caught) {
			await failed(caught);
		}
	}

	// Another box's link (a taken number) keeps this page: what was shown of the last one goes.
	$effect(() => {
		const which = id;
		untrack(() => {
			detail = null;
			notice = '';
			open = null;
			void load(which);
		});
	});
	onPullRefresh(() => load());

	const box = $derived(detail?.box ?? null);
	const safeUrl = $derived(box?.url && /^https?:\/\//i.test(box.url) ? box.url : null);
	const money = (rappen: number) => (discreet.on ? HIDDEN : formatMoney(rappen));
	const signed = (rounds: number) =>
		rounds > 0 ? `+${formatCount(rounds)}` : `−${formatCount(-rounds)}`;

	async function done(next: BoxDetail, said: string) {
		detail = next;
		open = null;
		notice = said;
		await load();
		await tick();
		document.getElementById('notice')?.focus();
	}

	async function remove() {
		if (!box) return;
		busy = true;
		try {
			await api.trashAmmoBox(box.id);
			lastDeletedBox.id = box.id;
			await goto(resolve('/ammo'));
		} catch (caught) {
			await failed(caught);
		} finally {
			busy = false;
		}
	}
</script>

{#snippet row(label: string, value: string | null | undefined)}
	{#if value}
		<dt>{label}</dt>
		<dd>{value}</dd>
	{/if}
{/snippet}

<main class="page ammo">
	<div class="top">
		<a href={resolve('/ammo')}>{m.ammo_back()}</a>
		<DiscreetSwitch />
	</div>
	{#if message}<p class="message" role="alert">{message}</p>{/if}

	{#if detail && box && type && lists}
		<h1 class="page-title">{m.ammo_box_named({ number: `#${box.box_no}` })}</h1>
		<p class="part">
			<a class="link" href={resolve('/ammo/types/[id]', { id: type.id })}>
				{productName(type, lists)} · {calibreName(lists, type.calibre_id)}
			</a>
		</p>
		{#if notice}<p id="notice" class="part notice" role="status" tabindex="-1">{notice}</p>{/if}

		<section class="card" aria-label={m.items_part_what()}>
			<dl>
				{@render row(m.ammo_f_remaining(), remainingOf(box))}
				{@render row(m.ammo_f_used(), formatCount(box.rounds_used))}
				{@render row(
					m.ammo_f_price_per_box(),
					box.price_rappen == null ? m.ammo_price_unknown() : money(box.price_rappen)
				)}
				{@render row(
					m.ammo_price_per_round(),
					box.price_per_round == null
						? ''
						: discreet.on
							? HIDDEN
							: formatPerRound(box.price_per_round)
				)}
				{@render row(m.items_f_purchase_date(), formatDate(box.purchase_date))}
				{@render row(m.items_f_vendor(), lists.vendors.find((v) => v.id === box.vendor_id)?.name)}
				{@render row(m.ammo_f_lot(), box.lot_no)}
				{@render row(m.items_f_article_no(), box.article_no)}
				{#if safeUrl}
					<dt>{m.items_f_url()}</dt>
					<dd>
						<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- another site, http(s) only -->
						<a href={safeUrl} target="_blank" rel="noopener noreferrer">{safeUrl}</a>
					</dd>
				{/if}
				{@render row(m.items_disposal_remark(), box.note)}
				{@render row(m.ammo_f_opened_on(), box.opened_on ? formatDate(box.opened_on) : '')}
				{@render row(m.ammo_f_emptied_on(), box.emptied_on ? formatDate(box.emptied_on) : '')}
			</dl>
		</section>

		{#if open === 'book' && data.me}
			<div class="part">
				<MovementForm
					{box}
					userId={data.me.id}
					ondone={(next) => done(next, m.ammo_booked())}
					oncancel={() => (open = null)}
				/>
			</div>
		{:else if open === 'edit' && data.me}
			<div class="part">
				<BoxForm
					{box}
					userId={data.me.id}
					ondone={(next) => done(next, m.lists_saved())}
					oncancel={() => (open = null)}
				/>
			</div>
		{:else if open === 'delete'}
			<div class="part warning" role="alert">
				<p>{m.ammo_box_delete_confirm({ number: `#${box.box_no}` })}</p>
				<div class="actions">
					<Button variant="tinted" onclick={() => (open = null)}>{m.action_cancel()}</Button>
					<Button variant="danger" disabled={busy} onclick={remove}>
						{m.items_delete_submit()}
					</Button>
				</div>
			</div>
		{:else}
			<div class="part actions">
				<Button onclick={() => (open = 'book')}>{m.ammo_book()}</Button>
				<Button variant="tinted" onclick={() => (open = 'edit')}>{m.items_edit()}</Button>
				<Button variant="danger" onclick={() => (open = 'delete')}>{m.items_delete()}</Button>
			</div>
		{/if}

		<section aria-labelledby="movements">
			<h2 id="movements">{m.ammo_movements()}</h2>
			{#if detail.movements.length === 0}
				<p class="muted">{m.ammo_movements_none()}</p>
			{:else}
				<ul class="card rows">
					{#each detail.movements as movement (movement.id)}
						<li class="row">
							<span>{formatDate(movement.date)}</span>
							<span class="main">
								{reasonLabel(movement.reason)}
								{#if movement.note}<span class="muted">· {movement.note}</span>{/if}
							</span>
							<span class="no">{signed(movement.rounds)}</span>
						</li>
					{/each}
				</ul>
			{/if}
		</section>
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>
