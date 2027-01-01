<script lang="ts">
	import { tick, untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import {
		api,
		failureOf,
		redirectFor,
		type Item,
		type ItemAccessories,
		type ItemUsage,
		type Lists
	} from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import { discreet, HIDDEN } from '#lib/discreet.svelte.ts';
	import AccessorySection from '#lib/items/AccessorySection.svelte';
	import { lastDeleted } from '#lib/items/deleted.svelte.ts';
	import DisposalForm from '#lib/items/DisposalForm.svelte';
	import MountHistory from '#lib/items/MountHistory.svelte';
	import MountSection from '#lib/items/MountSection.svelte';
	import SensitiveValue from '#lib/items/SensitiveValue.svelte';
	import UsageSection from '#lib/items/UsageSection.svelte';
	import { disposalLabel, hasCalibres, itemName } from '#lib/items/view.ts';
	import { formatDate, formatMoney, formatNumber } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { Button, DiscreetSwitch } from '#lib/ui/index.ts';

	let { data } = $props();

	/**
	 * One item (concept/flows.md 5): its fields, the class A values masked until tapped (each one apart), disposal and
	 * its undo, the move to the trash. No item name in the browser tab (concept/security-and-privacy.md 6).
	 */
	const id = $derived(page.params.id ?? '');
	let item = $state<Item | null>(null);
	let lists = $state<Lists | null>(null);
	let duplicates = $state<Item[]>([]);
	/** A weapon: its accessories and the free ones. An accessory: the active weapons. */
	let assigned = $state<ItemAccessories | null>(null);
	let free = $state<Item[]>([]);
	let weapons = $state<Item[]>([]);
	/** The possible other ends of an assignment, also disposed ones: the history names them. */
	let others = $state<Item[]>([]);
	/** A weapon or an accessory: how much and when it was used, and what was on what. */
	let usage = $state<ItemUsage | null>(null);
	let message = $state('');
	let notice = $state('');
	let disposing = $state(false);
	let confirmDelete = $state(false);
	let busy = $state(false);

	async function failed(caught: unknown) {
		const failure = failureOf(caught);
		const to = redirectFor(failure);
		if (to) await goto(resolve(to), { invalidateAll: true });
		else message = failureMessage(failure);
	}

	async function load(which: string = id) {
		try {
			const [found, all] = await Promise.all([api.item(which), api.lists()]);
			const other =
				found.kind === 'shooting' ? 'accessory' : found.kind === 'accessory' ? 'shooting' : null;
			const [on, counterparts, used] = await Promise.all([
				found.kind === 'shooting' ? api.accessories(which) : null,
				other ? api.items({ kind: other, status: 'all' }) : null,
				other ? api.itemUsage(which) : null
			]);
			if (which !== id) return;
			item = found;
			lists = all;
			assigned = on;
			others = counterparts?.items ?? [];
			const active = others.filter((o) => o.status === 'active');
			free = found.kind === 'shooting' ? active.filter((o) => !o.mount) : [];
			weapons = found.kind === 'accessory' ? active : [];
			usage = used;
			message = '';
			duplicates = await Promise.all(found.serial_duplicates.slice(0, 5).map((o) => api.item(o)));
		} catch (caught) {
			await failed(caught);
		}
	}

	// Another item's link (a duplicate serial number) keeps this page: what was shown of the last one goes.
	$effect(() => {
		const which = id;
		untrack(() => {
			item = null;
			duplicates = [];
			assigned = null;
			usage = null;
			notice = '';
			disposing = false;
			confirmDelete = false;
			void load(which);
		});
	});
	onPullRefresh(() => load());

	const named = <T extends { id: string; name: string }>(entries: T[] | undefined, key: unknown) =>
		entries?.find((entry) => entry.id === key)?.name ?? '';
	const money = (rappen: number | null | undefined) =>
		rappen == null ? '' : discreet.on ? HIDDEN : formatMoney(rappen);
	const safeUrl = (url: string | null | undefined) =>
		url && /^https?:\/\//i.test(url) ? url : null;

	async function act(action: () => Promise<Item>, said: string) {
		busy = true;
		message = '';
		try {
			item = await action();
			await load();
			notice = said;
		} catch (caught) {
			await failed(caught);
		} finally {
			busy = false;
		}
	}

	async function disposed(next: Item) {
		item = next;
		disposing = false;
		await load();
		notice = m.items_disposed();
		await tick();
		document.getElementById('notice')?.focus();
	}

	async function remove() {
		if (!item) return;
		busy = true;
		try {
			await api.deleteItem(item.id);
			lastDeleted.id = item.id;
			await goto(resolve('/items'));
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

{#snippet secret(
	field: 'serial_number' | 'notes' | 'lender' | 'disposal_buyer' | 'disposal_note',
	label: string
)}
	<dt>{label}</dt>
	<dd>
		{#key item?.id}
			<SensitiveValue itemId={id} {field} {label} />
		{/key}
	</dd>
{/snippet}

<main class="page">
	<header>
		<p><a href={resolve('/items')}>{m.items_back_to_list()}</a></p>
		<DiscreetSwitch />
	</header>

	{#if message}<p class="message" role="alert">{message}</p>{/if}

	{#if item && lists}
		<h1 class="page-title">{itemName(item, lists, discreet.on)}</h1>
		<ul class="badges">
			<li>{named(lists.categories, item.category_id)}</li>
			{#if item.subcategory_id}<li>{named(lists.subcategories, item.subcategory_id)}</li>{/if}
			{#if item.ownership === 'borrowed'}<li>{m.items_borrowed()}</li>{/if}
			{#if item.to_complete}<li>{m.items_to_complete()}</li>{/if}
			{#if item.disposal}
				<li class="archived">{disposalLabel(item.disposal.kind)}</li>
			{:else}
				<li class="active">{m.items_status_active()}</li>
			{/if}
		</ul>

		{#if notice}
			<p id="notice" class="notice" role="status" tabindex="-1">{notice}</p>
		{/if}

		{#if duplicates.length > 0}
			<div class="warning" role="status">
				<p>{m.items_serial_duplicates()}</p>
				<ul>
					{#each duplicates as other (other.id)}
						<li>
							<a href={resolve('/items/[id]', { id: other.id })}>
								{itemName(other, lists, discreet.on)}
							</a>
						</li>
					{/each}
				</ul>
			</div>
		{/if}

		<section class="card" aria-labelledby="facts">
			<h2 id="facts">{m.items_part_what()}</h2>
			<dl>
				{@render row(m.items_f_manufacturer(), named(lists.manufacturers, item.manufacturer_id))}
				{@render row(m.items_f_model(), item.model)}
				{@render row(m.items_f_label(), item.label)}
				{#if hasCalibres(item.kind)}
					{@render row(
						m.items_f_calibres(),
						item.calibre_ids.map((c) => named(lists?.calibres, c)).join(', ')
					)}
				{/if}
				{#if item.has_serial_number}{@render secret('serial_number', m.items_f_serial())}{/if}
				{@render row(m.items_f_description(), item.description)}
				{@render row(
					m.items_f_quantity(),
					item.quantity > 1 ? formatNumber(String(item.quantity)) : ''
				)}
				{@render row(
					m.items_f_condition(),
					item.condition === 'new'
						? m.items_condition_new()
						: item.condition === 'used'
							? m.items_condition_used()
							: ''
				)}
				{#if item.has_lender}{@render secret('lender', m.items_f_lender())}{/if}
				{#if item.kind === 'shooting'}
					{@render row(m.items_f_prep(), money(item.prep_rate_rappen))}
				{/if}
				{#if item.has_notes}{@render secret('notes', m.items_f_notes())}{/if}
			</dl>
		</section>

		{#if usage}
			{#key item.id}
				<UsageSection {usage} {lists} accessory={item.kind === 'accessory'} />
				{#if usage.periods.length > 0}
					<MountHistory
						periods={usage.periods}
						items={others}
						{lists}
						accessory={item.kind === 'accessory'}
					/>
				{/if}
			{/key}
		{/if}

		<section class="card" aria-labelledby="purchase">
			<h2 id="purchase">
				{item.ownership === 'borrowed' ? m.items_part_borrowed() : m.items_part_purchase()}
			</h2>
			<dl>
				{@render row(
					item.ownership === 'borrowed' ? m.items_f_borrowed_since() : m.items_f_purchase_date(),
					item.purchase_date ? formatDate(item.purchase_date) : ''
				)}
				{@render row(m.items_f_vendor(), named(lists.vendors, item.vendor_id))}
				{@render row(m.items_f_list_price(), money(item.list_price_rappen))}
				{@render row(m.items_f_paid_price(), money(item.paid_price_rappen))}
				{#if safeUrl(item.purchase_url)}
					<dt>{m.items_f_url()}</dt>
					<dd>
						<!-- Opened only on a tap, in a new tab that knows nothing of this one. -->
						<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- another site, http(s) only -->
						<a href={safeUrl(item.purchase_url)} target="_blank" rel="noopener noreferrer">
							{item.purchase_url}
						</a>
					</dd>
				{/if}
				{@render row(m.items_f_article_no(), item.article_no)}
			</dl>
		</section>

		{#if !item.disposal && data.me}
			{#key item.id}
				{#if item.kind === 'shooting' && assigned}
					<AccessorySection {item} {lists} userId={data.me.id} {assigned} {free} reload={load} />
				{:else if item.kind === 'accessory'}
					<MountSection {item} {lists} userId={data.me.id} {weapons} reload={load} />
				{/if}
			{/key}
		{/if}

		{#if item.disposal}
			<section class="card" aria-labelledby="disposal">
				<h2 id="disposal">{m.items_disposal_title()}</h2>
				<dl>
					{@render row(m.items_disposal_kind(), disposalLabel(item.disposal.kind))}
					{@render row(m.items_disposal_date(), formatDate(item.disposal.date))}
					{@render row(m.items_disposal_price(), money(item.disposal.price_rappen))}
					{#if item.disposal.has_buyer}
						{@render secret('disposal_buyer', m.items_disposal_buyer())}
					{/if}
					{#if item.disposal.has_note}
						{@render secret('disposal_note', m.items_disposal_remark())}
					{/if}
				</dl>
				<Button
					variant="tinted"
					disabled={busy}
					onclick={() => act(() => api.undoDisposal(id), m.items_disposal_undone())}
				>
					{m.items_disposal_undo()}
				</Button>
			</section>
		{/if}

		{#if disposing && data.me}
			<section class="card">
				<DisposalForm
					{item}
					userId={data.me.id}
					accessories={(assigned?.accessories ?? []).map((a) => ({
						id: a.id,
						name: itemName(a, lists, discreet.on),
						borrowed: a.ownership === 'borrowed'
					}))}
					ondone={disposed}
					oncancel={() => (disposing = false)}
					onconflict={() => load()}
				/>
			</section>
		{:else}
			<div class="actions">
				<Button href={resolve('/items/[id]/edit', { id })}>{m.items_edit()}</Button>
				{#if !item.disposal}
					<Button variant="tinted" onclick={() => (disposing = true)}>{m.items_dispose()}</Button>
				{/if}
			</div>
			{#if confirmDelete}
				<div class="warning" role="alert">
					<p>{m.items_delete_confirm({ name: itemName(item, lists, discreet.on) })}</p>
					<div class="actions">
						<Button variant="tinted" onclick={() => (confirmDelete = false)}>
							{m.action_cancel()}
						</Button>
						<Button variant="danger" disabled={busy} onclick={remove}>
							{m.items_delete_submit()}
						</Button>
					</div>
				</div>
			{:else}
				<div class="actions">
					<Button variant="danger" onclick={() => (confirmDelete = true)}>
						{m.items_delete()}
					</Button>
				</div>
			{/if}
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
	a {
		color: var(--primary);
		overflow-wrap: anywhere;
	}
	header a,
	.warning a {
		display: inline-flex;
		align-items: center;
		min-height: var(--tap);
	}
	.badges {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		margin: var(--space-3) 0 var(--space-4);
		padding: 0;
		list-style: none;
	}
	.badges li {
		padding: 0 var(--space-2);
		border-radius: var(--radius-control);
		background: var(--tint);
		color: var(--primary);
		font-size: var(--text-footnote);
		font-weight: 600;
	}
	.badges .active {
		background: var(--ok-bg);
		color: var(--ok);
	}
	.badges .archived {
		background: var(--surface2);
		color: var(--text);
	}
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		margin-bottom: var(--space-4);
	}
	h2 {
		font-size: var(--text-body);
	}
	dl {
		display: grid;
		grid-template-columns: minmax(6rem, auto) minmax(0, 1fr);
		gap: var(--space-2) var(--space-3);
		align-items: baseline;
		margin: 0;
	}
	dt {
		color: var(--muted);
		font-size: var(--text-footnote);
	}
	dd {
		margin: 0;
		min-width: 0;
		overflow-wrap: anywhere;
		white-space: pre-line;
		font-variant-numeric: tabular-nums;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		margin-bottom: var(--space-3);
	}
	.warning {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin-bottom: var(--space-4);
		padding: var(--space-3);
		border-radius: var(--radius-control);
		background: var(--warn-bg);
		color: var(--warn);
	}
	.warning ul {
		margin: 0;
		padding-left: var(--space-5);
	}
	.warning a {
		color: var(--warn);
		font-weight: 600;
	}
	.notice {
		margin-bottom: var(--space-3);
		color: var(--ok);
	}
	.message {
		margin-bottom: var(--space-3);
		color: var(--danger);
	}
</style>
