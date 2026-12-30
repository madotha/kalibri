<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import {
		api,
		failureOf,
		redirectFor,
		type Calibre,
		type Facility,
		type ListEntry,
		type ListName,
		type Lists,
		type Place
	} from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import EntryForm from '#lib/lists/EntryForm.svelte';
	import { entriesOf, facilitiesOf, listOf, sectionLabel, type Section } from '#lib/lists/view.ts';
	import { formatMoney } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { Button, ChoiceGroup } from '#lib/ui/index.ts';

	let { data } = $props();

	/**
	 * Mehr → Listen (M1.3): the values that forms offer. One list at a time; an entry opens in place to rename, edit,
	 * hide, merge or delete it; a category shows its subcategories below it, a place its facilities (M2.1).
	 */
	const SECTIONS: Section[] = ['items', 'ammo', 'calibres', 'manufacturers', 'vendors', 'places'];

	let lists = $state<Lists | null>(null);
	let section = $state('items');
	const current = $derived(section as Section);
	/** The open form: an entry's ID, `new`, or `new:<parent>` for a subcategory or facility. */
	let open = $state<string | null>(null);
	let message = $state('');
	let notice = $state('');

	const userId = $derived(data.me?.id ?? '');
	const entries = $derived(lists ? entriesOf(lists, current) : []);
	/** The list of the entries shown below each entry of this one, if any. */
	const childList = $derived<ListName | null>(
		current === 'items' || current === 'ammo'
			? 'subcategories'
			: current === 'places'
				? 'facilities'
				: null
	);
	const under = (parent: string): ListEntry[] => {
		if (current === 'places')
			return lists ? facilitiesOf(lists.facilities, parent) : ([] as ListEntry[]);
		return lists?.subcategories.filter((s) => s.category_id === parent) ?? [];
	};
	function detailOf(entry: ListEntry): string {
		if (current === 'calibres') return (entry as Calibre).aliases.join(', ');
		if (current === 'places' && 'place_id' in entry) {
			const rate = (entry as Facility).rate_rappen;
			return rate == null ? '' : m.lists_per_hour({ amount: formatMoney(rate) });
		}
		return current === 'places' ? ((entry as Place).note ?? '') : '';
	}

	async function load() {
		try {
			lists = await api.lists();
			message = '';
		} catch (caught) {
			const failure = failureOf(caught);
			const to = redirectFor(failure);
			if (to) await goto(resolve(to), { invalidateAll: true });
			else message = failureMessage(failure);
		}
	}

	/** Back to where the list was opened from: the stock view ("Mindestbestand"), else the start page. */
	const back = $derived(page.url.searchParams.has('calibre') ? resolve('/ammo') : resolve('/'));

	/** From the stock view ("Mindestbestand"): that calibre, open and in sight. */
	async function openAsked() {
		const asked = page.url.searchParams.get('calibre');
		await load();
		if (!asked || !lists?.calibres.some((c) => c.id === asked)) return;
		section = 'calibres';
		open = asked;
		await tick();
		const row = document.getElementById(`row-${asked}`);
		row?.focus({ preventScroll: true });
		row?.scrollIntoView();
	}

	onMount(() => void openAsked());
	onPullRefresh(load);

	function toggle(key: string) {
		notice = '';
		open = open === key ? null : key;
	}

	/** Closed again: the keyboard is back where it came from. */
	async function close(key: string, said: string) {
		open = null;
		notice = said;
		await tick();
		(document.getElementById(`row-${key}`) ?? document.getElementById('add'))?.focus();
	}
</script>

{#snippet form(list: ListName, entry: ListEntry | null, key: string, parent?: string)}
	{#if lists}
		<EntryForm
			{lists}
			{list}
			{entry}
			scope={current === 'items' ? 'item' : current === 'ammo' ? 'ammo' : undefined}
			parentId={parent}
			{userId}
			reload={load}
			ondone={(said) => close(key, said)}
			oncancel={() => close(key, '')}
		/>
	{/if}
{/snippet}

{#snippet row(list: ListName, entry: ListEntry, detail: string)}
	<button
		type="button"
		class="row"
		id="row-{entry.id}"
		aria-expanded={open === entry.id}
		onclick={() => toggle(entry.id)}
	>
		<span class="name">{entry.name}</span>
		{#if entry.hidden}<span class="badge">{m.lists_hidden_badge()}</span>{/if}
		{#if detail}<span class="detail">{detail}</span>{/if}
	</button>
	{#if open === entry.id}
		{#key entry.id}
			{@render form(list, entry, entry.id)}
		{/key}
	{/if}
{/snippet}

<main class="page">
	<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolved above -->
	<p><a href={back}>{m.action_back()}</a></p>
	<h1 class="page-title">{m.lists_title()}</h1>

	<ChoiceGroup
		label={m.lists_which()}
		options={SECTIONS.map((value) => ({ value, label: sectionLabel(value) }))}
		bind:value={
			() => section,
			(value) => {
				section = value;
				open = null;
				notice = '';
			}
		}
	/>

	{#if notice}<p class="notice" role="status">{notice}</p>{/if}
	{#if message}<p class="message" role="alert">{message}</p>{/if}

	{#if lists}
		<section aria-labelledby="list-title">
			<h2 id="list-title">{sectionLabel(current)}</h2>
			<Button id="add" onclick={() => toggle('new')} aria-expanded={open === 'new'}>
				{m.lists_new_entry()}
			</Button>
			{#if open === 'new'}
				<div class="card">
					{#key current}
						{@render form(listOf(current), null, 'new')}
					{/key}
				</div>
			{/if}
			{#if entries.length === 0}
				<p class="empty">{m.lists_empty()}</p>
			{:else}
				<ul class="card entries">
					{#each entries as entry (entry.id)}
						<li>
							{@render row(listOf(current), entry, detailOf(entry))}
							{#if childList}
								<ul class="sub">
									{#each under(entry.id) as child (child.id)}
										<li>{@render row(childList, child, detailOf(child))}</li>
									{/each}
								</ul>
								{#if open === entry.id || open === `new:${entry.id}`}
									<Button variant="plain" onclick={() => toggle(`new:${entry.id}`)}>
										{childList === 'facilities'
											? m.lists_new_facility()
											: m.lists_new_subcategory()}
									</Button>
									{#if open === `new:${entry.id}`}
										{@render form(childList, null, `new:${entry.id}`, entry.id)}
									{/if}
								{/if}
							{/if}
						</li>
					{/each}
				</ul>
			{/if}
		</section>
	{:else if !message}
		<p class="empty" role="status">{m.setup_loading()}</p>
	{/if}
</main>

<style>
	a {
		display: inline-flex;
		align-items: center;
		min-height: var(--tap);
		color: var(--primary);
	}
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		margin-top: var(--space-4);
	}
	h2 {
		font-size: var(--text-title);
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.entries {
		padding: var(--space-1) var(--space-4);
	}
	.entries > li + li {
		border-top: 1px solid var(--border);
	}
	.sub {
		padding-left: var(--space-5);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-1) var(--space-2);
		width: 100%;
		min-height: var(--tap);
		padding: var(--space-2) 0;
		border: 0;
		background: transparent;
		text-align: start;
		overflow-wrap: anywhere;
		cursor: pointer;
	}
	.name {
		font-weight: 600;
	}
	.sub .name {
		font-weight: 400;
	}
	.badge {
		padding: 0 var(--space-2);
		border-radius: var(--radius-control);
		background: var(--surface2);
		color: var(--text);
		font-size: var(--text-footnote);
	}
	.detail {
		flex-basis: 100%;
		color: var(--muted);
		font-size: var(--text-footnote);
	}
	.empty {
		color: var(--muted);
	}
	.notice {
		margin-top: var(--space-3);
		color: var(--ok);
	}
	.message {
		margin-top: var(--space-3);
		color: var(--danger);
	}
</style>
