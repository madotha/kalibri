<script lang="ts">
	import { onDestroy, onMount, untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import {
		api,
		failureOf,
		redirectFor,
		type Item,
		type ItemFilter,
		type ItemList,
		type Lists
	} from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import { discreet, HIDDEN } from '#lib/discreet.svelte.ts';
	import { lastDeleted } from '#lib/items/deleted.svelte.ts';
	import {
		disposalLabel,
		groupItems,
		itemDetail,
		itemName,
		sortItems,
		type Sort
	} from '#lib/items/view.ts';
	import { formatCount, formatDate, formatMoney, formatNumber } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { Button, DiscreetSwitch, TextField } from '#lib/ui/index.ts';

	/**
	 * Inventar (concept/flows.md 5.2): search over manufacturer, model, description and label; filters by Art,
	 * Unterklasse, calibre and status; grouped by Art with "Leihwaffen" and "Archiv" of their own; totals of the own,
	 * active items shown. A full serial number is found apart, through its keyed hash, in the body of a request (never in
	 * a URL), and is not kept anywhere.
	 */
	let list = $state<ItemList | null>(null);
	let lists = $state<Lists | null>(null);
	let message = $state('');

	let q = $state('');
	let categoryId = $state('');
	let subcategoryId = $state('');
	let calibreId = $state('');
	let status = $state<'active' | 'all' | 'disposed'>('active');
	let sort = $state<Sort>('name');

	/** The open task "Zubehör zuordnen": only the accessories on no weapon (also from the overview's link). */
	let unassigned = $state(page.url.searchParams.get('unassigned') === 'true');

	/** The open task "zu ergänzen" (the overview's link): only the items an import made and nobody saved since. */
	let toComplete = $state(page.url.searchParams.get('to_complete') === 'true');

	/** The serial search: typed in memory only; its result narrows the list to these items. */
	let serial = $state('');
	let serialMatches = $state<string[] | null>(null);
	let serialMessage = $state('');

	/** Said after a deletion elsewhere (the detail page), with its undo. */
	let notice = $state('');
	let undoId = $state<string | null>(null);

	const filter = $derived<ItemFilter>({
		q: q.trim(),
		category_id: categoryId,
		subcategory_id: subcategoryId,
		calibre_id: calibreId,
		status: toComplete ? 'all' : status,
		unassigned,
		to_complete: toComplete
	});

	async function failed(caught: unknown) {
		const failure = failureOf(caught);
		const to = redirectFor(failure);
		if (to) await goto(resolve(to), { invalidateAll: true });
		else message = failureMessage(failure);
	}

	/** Answers that arrive after a newer request are dropped. */
	let asked = 0;
	async function load() {
		const mine = ++asked;
		try {
			const [items, all] = await Promise.all([api.items(filter), api.lists()]);
			if (mine !== asked) return;
			list = items;
			lists = all;
			message = '';
		} catch (caught) {
			if (mine === asked) await failed(caught);
		}
	}

	onMount(() => {
		if (lastDeleted.id) {
			notice = m.items_deleted();
			undoId = lastDeleted.id;
			lastDeleted.id = null;
		}
	});
	onPullRefresh(load);

	// A new filter loads the list again; typing waits for a pause.
	let timer: ReturnType<typeof setTimeout> | null = null;
	$effect(() => {
		JSON.stringify(filter);
		if (timer !== null) clearTimeout(timer);
		timer = setTimeout(load, untrack(() => list) === null ? 0 : 250);
	});
	onDestroy(() => {
		if (timer !== null) clearTimeout(timer);
	});

	async function findSerial(event: SubmitEvent) {
		event.preventDefault();
		const typed = serial.trim();
		if (typed === '') return;
		serialMessage = '';
		try {
			const { item_ids } = await api.serialSearch(typed);
			serialMatches = item_ids;
			if (item_ids.length === 0) serialMessage = m.items_serial_search_none();
			// Searched for, nothing more: the number is not kept.
			serial = '';
		} catch (caught) {
			const failure = failureOf(caught);
			const to = redirectFor(failure);
			if (to) await goto(resolve(to), { invalidateAll: true });
			else serialMessage = failureMessage(failure);
		}
	}

	async function undoDelete() {
		if (!undoId) return;
		try {
			await api.restoreItem(undoId);
			notice = m.items_restored();
			undoId = null;
			await load();
		} catch (caught) {
			await failed(caught);
		}
	}

	const name = (item: Item) => itemName(item, lists, discreet.on);
	const shown = $derived(
		(list?.items ?? []).filter((item) => serialMatches === null || serialMatches.includes(item.id))
	);
	const groups = $derived(
		groupItems(shown, lists).map((group) => ({
			...group,
			items: sortItems(group.items, sort, name)
		}))
	);
	const itemCategories = $derived(
		lists?.categories.filter((c) => c.scope === 'item' && (!c.hidden || c.id === categoryId)) ?? []
	);
	const filterSubcategories = $derived(
		lists?.subcategories.filter(
			(s) => s.category_id === categoryId && (!s.hidden || s.id === subcategoryId)
		) ?? []
	);
	const filterCalibres = $derived(
		lists?.calibres.filter((c) => !c.hidden || c.id === calibreId) ?? []
	);
	const filtered = $derived(
		q.trim() !== '' || categoryId !== '' || calibreId !== '' || serialMatches !== null
	);
	/** Narrows the list to them, whatever was filtered before. */
	function showUnassigned() {
		q = '';
		categoryId = subcategoryId = calibreId = '';
		status = 'active';
		serialMatches = null;
		toComplete = false;
		unassigned = true;
	}
	/** What a weapon's or accessory's row adds when the list is sorted by use. */
	const usedBy = (item: Item) => {
		if (item.kind !== 'shooting' && item.kind !== 'accessory') return '';
		if (sort === 'used')
			return item.last_used ? m.items_usage_last({ date: formatDate(item.last_used) }) : '';
		if (sort !== 'rounds' || discreet.on) return '';
		const count = formatCount(item.round_count);
		return m.items_usage_count({
			count: item.rounds_approximate ? m.ses_approximately({ count }) : count
		});
	};
	const detail = (item: Item) =>
		[
			itemDetail(item, lists),
			usedBy(item),
			item.accessory_count > 0 && !discreet.on
				? m.accessories_count({ count: formatNumber(String(item.accessory_count)) })
				: ''
		]
			.filter(Boolean)
			.join(' · ');
	const money = (rappen: number | null | undefined) =>
		rappen == null ? '' : discreet.on ? HIDDEN : formatMoney(rappen);
</script>

<main class="page">
	<header>
		<p><a href={resolve('/')}>{m.action_back()}</a></p>
		<DiscreetSwitch />
	</header>
	<h1 class="page-title">{m.items_title()}</h1>

	<Button href={resolve('/items/new')} size="large">{m.items_new()}</Button>

	{#if notice}
		<div class="notice" role="status">
			<p>{notice}</p>
			{#if undoId}<Button variant="tinted" onclick={undoDelete}>{m.items_undo()}</Button>{/if}
		</div>
	{/if}

	{#if toComplete}
		<div class="task">
			<p>{m.items_to_complete_only()}</p>
			<Button variant="tinted" onclick={() => (toComplete = false)}>
				{m.accessories_task_clear()}
			</Button>
		</div>
	{/if}

	{#if unassigned}
		<div class="task">
			<Button variant="tinted" onclick={() => (unassigned = false)}>
				{m.accessories_task_clear()}
			</Button>
		</div>
	{:else if list && list.unassigned_accessories > 0}
		<div class="task">
			<Button variant="outline" onclick={showUnassigned}>
				{discreet.on
					? m.accessories_task_hidden()
					: m.accessories_task({ count: formatNumber(String(list.unassigned_accessories)) })}
			</Button>
		</div>
	{/if}

	<div class="filters" role="search">
		<TextField
			label={m.items_search()}
			type="search"
			bind:value={q}
			hint={m.items_search_hint()}
			autocomplete="off"
			enterkeyhint="search"
		/>
		<div class="selects">
			<div class="select">
				<label for="filter-category">{m.items_f_category()}</label>
				<select
					id="filter-category"
					bind:value={
						() => categoryId,
						(value) => {
							categoryId = value;
							subcategoryId = '';
						}
					}
				>
					<option value="">{m.items_all()}</option>
					{#each itemCategories as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
				</select>
			</div>
			{#if categoryId && filterSubcategories.length > 0}
				<div class="select">
					<label for="filter-subcategory">{m.items_f_subcategory()}</label>
					<select id="filter-subcategory" bind:value={subcategoryId}>
						<option value="">{m.items_all()}</option>
						{#each filterSubcategories as s (s.id)}<option value={s.id}>{s.name}</option>{/each}
					</select>
				</div>
			{/if}
			<div class="select">
				<label for="filter-calibre">{m.items_f_calibres()}</label>
				<select id="filter-calibre" bind:value={calibreId}>
					<option value="">{m.items_all()}</option>
					{#each filterCalibres as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
				</select>
			</div>
			<div class="select">
				<label for="filter-status">{m.items_status()}</label>
				<select id="filter-status" bind:value={status}>
					<option value="active">{m.items_status_active()}</option>
					<option value="all">{m.items_status_all()}</option>
					<option value="disposed">{m.items_status_disposed()}</option>
				</select>
			</div>
			<div class="select">
				<label for="sort">{m.items_sort()}</label>
				<select id="sort" bind:value={sort}>
					<option value="name">{m.items_sort_name()}</option>
					<option value="date">{m.items_sort_date()}</option>
					<option value="price">{m.items_sort_price()}</option>
					<option value="used">{m.items_sort_used()}</option>
					<option value="rounds">{m.items_sort_rounds()}</option>
				</select>
			</div>
		</div>
		<details>
			<summary>{m.items_serial_search()}</summary>
			<form class="serial" onsubmit={findSerial}>
				<TextField
					label={m.items_serial_search_field()}
					bind:value={serial}
					hint={m.items_serial_search_hint()}
					autocomplete="off"
					autocapitalize="characters"
					spellcheck="false"
				/>
				<Button type="submit" variant="tinted">{m.items_serial_search_submit()}</Button>
			</form>
			{#if serialMessage}<p class="hint" role="status">{serialMessage}</p>{/if}
			{#if serialMatches !== null}
				<Button
					variant="plain"
					onclick={() => {
						serialMatches = null;
						serialMessage = '';
					}}
				>
					{m.items_serial_search_clear()}
				</Button>
			{/if}
		</details>
	</div>

	{#if message}<p class="message" role="alert">{message}</p>{/if}

	{#if list}
		{#if groups.length === 0}
			<p class="empty">{filtered ? m.items_empty_filter() : m.items_empty()}</p>
		{/if}
		{#each groups as group (group.key)}
			<section aria-labelledby="group-{group.key}">
				<h2 id="group-{group.key}">
					{group.title}
					{#if !discreet.on}<span class="count">
							{formatNumber(String(group.items.length))}
						</span>{/if}
				</h2>
				<ul class="card rows">
					{#each group.items as item (item.id)}
						<li>
							<a class="row" href={resolve('/items/[id]', { id: item.id })}>
								<span class="main">
									<span class="name">{name(item)}</span>
									<span class="detail">
										{#if item.disposal}
											{m.items_disposed_on({
												kind: disposalLabel(item.disposal.kind),
												date: formatDate(item.disposal.date)
											})}
										{:else}
											{detail(item)}
										{/if}
									</span>
								</span>
								{#if item.paid_price_rappen != null && item.ownership === 'own'}
									<span class="price">{money(item.paid_price_rappen)}</span>
								{/if}
							</a>
						</li>
					{/each}
				</ul>
			</section>
		{/each}
		<footer class="totals" aria-label={m.items_totals()}>
			{#if discreet.on}
				<p>{m.items_totals_hidden()}</p>
			{:else}
				<p>
					{m.items_totals_count({ count: formatNumber(String(list.totals.count)) })} ·
					{m.items_totals_value({ value: formatMoney(list.totals.paid_rappen) })}
				</p>
				{#if list.totals.without_paid_price > 0}
					<p>
						{m.items_totals_without_price({
							count: formatNumber(String(list.totals.without_paid_price))
						})}
					</p>
				{/if}
				{#if list.totals.borrowed > 0 || list.totals.disposed > 0}
					<p>
						{m.items_totals_apart({
							borrowed: formatNumber(String(list.totals.borrowed)),
							disposed: formatNumber(String(list.totals.disposed))
						})}
					</p>
				{/if}
			{/if}
		</footer>
	{:else if !message}
		<p class="empty" role="status">{m.setup_loading()}</p>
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
	}
	header a {
		display: inline-flex;
		align-items: center;
		min-height: var(--tap);
	}
	h1 {
		margin-bottom: var(--space-3);
	}
	.task {
		margin-top: var(--space-3);
	}
	.filters {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin-block: var(--space-4);
	}
	.selects {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2) var(--space-3);
	}
	.select {
		display: flex;
		flex: 1 1 9rem;
		flex-direction: column;
		gap: var(--space-1);
		min-width: 0;
	}
	label,
	.hint {
		font-size: var(--text-footnote);
		color: var(--muted);
	}
	select {
		width: 100%;
		min-height: var(--tap);
		padding: 0 var(--space-2);
		border: 1px solid var(--field-border);
		border-radius: var(--radius-control);
		background: var(--surface);
		color: var(--text);
		font: inherit;
		font-size: var(--input-size);
	}
	summary {
		display: flex;
		align-items: center;
		min-height: var(--tap);
		color: var(--primary);
		font-weight: 600;
		cursor: pointer;
	}
	.serial {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: var(--space-2);
	}
	.serial > :global(:first-child) {
		flex: 1 1 12rem;
	}
	section {
		margin-top: var(--space-4);
	}
	h2 {
		display: flex;
		align-items: baseline;
		gap: var(--space-2);
		margin: 0 0 var(--space-2);
		font-size: var(--text-body);
	}
	.count {
		color: var(--muted);
		font-weight: 400;
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.rows {
		padding: 0 var(--space-4);
	}
	.rows > li + li {
		border-top: 1px solid var(--border);
	}
	.row {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		min-height: var(--tap);
		padding: var(--space-2) 0;
		color: var(--text);
		text-decoration: none;
	}
	.main {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.name {
		font-weight: 600;
	}
	.detail {
		color: var(--muted);
		font-size: var(--text-footnote);
	}
	.price {
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
	.totals {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		margin-top: var(--space-4);
		color: var(--muted);
		font-size: var(--text-footnote);
	}
	.notice {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		margin-top: var(--space-3);
		color: var(--ok);
	}
	.empty {
		margin-top: var(--space-4);
		color: var(--muted);
	}
	.message {
		margin-top: var(--space-3);
		color: var(--danger);
	}
</style>
