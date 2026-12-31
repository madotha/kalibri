<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import {
		api,
		failureOf,
		fieldErrors,
		type Event,
		type Item,
		type Lists
	} from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { failureHere } from '#lib/ammo/fail.ts';
	import { discreet } from '#lib/discreet.svelte.ts';
	import { FormDraft } from '#lib/draft.svelte.ts';
	import { itemName } from '#lib/items/view.ts';
	import { formatCount, formatDate, rappenText } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { lineCount } from '#lib/sessions/view.ts';
	import { Button, NumberInput } from '#lib/ui/index.ts';
	import Costs from './Costs.svelte';
	import Details from './Details.svelte';
	import {
		eventInput,
		eventValues,
		previewSettlement,
		read,
		resultTable,
		type CostValues,
		type EventValues,
		type Person
	} from './model.ts';
	import Result from './Result.svelte';
	import { boxLabel, personName, resultLabels } from './view.ts';

	interface Props {
		event: Event;
		lists: Lists;
		/** All weapons, also those in the trash or gone: preparation rows name them. */
		weapons: Item[];
		suggestions: string[];
		userId: string;
		/** The server's answer to a save or to "Abschliessen". */
		onupdated: (event: Event) => void;
		reload: () => Promise<void>;
	}

	let { event, lists, weapons, suggestions, userId, onupdated, reload }: Props = $props();

	/**
	 * A draft event (concept/flows.md 4): everything of it in one form and one save, the sessions on their own page.
	 * What is typed stays on the device until saved; the result below follows it at once, and after a save shows what
	 * the server calculated.
	 */
	const draft = new FormDraft<EventValues>(
		untrack(() => userId),
		untrack(() => `event.${event.id}`),
		untrack(() => eventValues(event)),
		(stored, initial) => stored.version === initial.version
	);
	const values = $derived(draft.values);
	// A newer event from the server (a pull, a session saved elsewhere): taken over unless something is typed.
	$effect(() => {
		const next = eventValues(event);
		untrack(() => {
			if (next.version !== draft.values.version && !draft.changed) draft.saved(next);
		});
	});

	const people = $derived(read<Person[]>(values.people, []));
	const costs = $derived(read<CostValues[]>(values.costs, []));
	const rates = $derived(read<Record<string, string>>(values.rates, {}));
	const prices = $derived(read<Record<string, string>>(values.prices, {}));
	const used = $derived(Object.fromEntries(event.participants.map((p) => [p.id, p.lines])));
	const view = $derived(event.settlement ?? null);
	const preview = $derived(view && draft.changed ? previewSettlement(view, values) : null);
	const table = $derived(
		view && (!draft.changed || preview) ? resultTable(view, resultLabels(), preview, values) : null
	);
	const names = $derived(
		draft.changed
			? people.map(personName)
			: event.participants.map((p) => (p.is_self ? m.ev_me() : (p.name ?? '')))
	);
	const unpriced = $derived(
		(view?.boxes ?? []).filter(
			(box) => (box.price_rappen == null || box.price_typed) && box.rounds.some((r) => r > 0)
		)
	);

	const weaponName = (id: string) => {
		const item = weapons.find((w) => w.id === id);
		return item ? itemName(item, lists, discreet.on) : m.ses_weapon_trashed();
	};

	let busy = $state(false);
	let message = $state('');
	let notice = $state('');
	let errors = $state<Record<string, string>>({});
	let asking = $state<'finalise' | 'delete' | null>(null);
	let online = $state(true);
	onMount(() => (online = navigator.onLine));

	const error = (field: string) =>
		errors[field]
			? fieldMessage(field.replace(/^(participants|cost_lines)\[\d+\]\./, ''), errors[field])
			: undefined;

	const set = (part: Partial<EventValues>) => Object.assign(draft.values, part);

	/** A facility with an hourly rate brings its "Standmiete" line, once. */
	function place(to: string, facility: string) {
		const rate = lists.facilities.find((f) => f.id === facility)?.rate_rappen;
		if (rate != null && facility !== values.facility && !costs.some((c) => c.section === 'service'))
			set({
				costs: JSON.stringify([
					...costs,
					{
						key: 'rent',
						id: '',
						section: 'service',
						description: m.ev_rent(),
						quantity: '1',
						price: rappenText(rate),
						split: 'by_shots',
						excluded: [],
						amounts: {}
					}
				])
			});
		set({ place: to, facility });
	}

	async function failed(caught: unknown) {
		if (failureOf(caught).kind === 'network') {
			message = m.ses_offline();
			return;
		}
		const failure = await failureHere(caught);
		if (!failure) return;
		errors = fieldErrors(failure);
		message = failureMessage(failure) || m.items_check_fields();
	}

	/** Saves what is typed; false when it could not. */
	async function save(): Promise<boolean> {
		const built = eventInput(
			values,
			event.prep_rates.map((r) => r.item_id)
		);
		errors = built.errors;
		message = '';
		notice = '';
		if (Object.keys(built.errors).length > 0) {
			message = m.items_check_fields();
			return false;
		}
		busy = true;
		try {
			const saved = await api.updateEvent(event.id, built.input);
			draft.saved(eventValues(saved));
			onupdated(saved);
			notice = m.ev_saved();
			return true;
		} catch (caught) {
			await failed(caught);
			return false;
		} finally {
			busy = false;
		}
	}

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (!busy) await save();
	}

	/** Ctrl or ⌘ with Enter saves from anywhere in the form. */
	let form = $state<HTMLFormElement>();
	function saveKey(e: KeyboardEvent) {
		if (e.key !== 'Enter' || !(e.ctrlKey || e.metaKey) || !form?.contains(e.target as Node)) return;
		e.preventDefault();
		form.requestSubmit();
	}

	/** To the shots, saving first: what is typed here must not be lost to the newer version a session makes. */
	async function shots(session: string | null) {
		if (draft.changed && !(await save())) return;
		const to = resolve('/events/[id]/shots', { id: event.id });
		// eslint-disable-next-line svelte/no-navigation-without-resolve -- resolved, with a query
		await goto(session ? `${to}?session=${session}` : to);
	}

	async function finalise() {
		busy = true;
		message = '';
		try {
			const done = await api.finaliseEvent(event.id, event.version);
			draft.discard();
			onupdated(done);
		} catch (caught) {
			await failed(caught);
		} finally {
			busy = false;
			asking = null;
		}
	}

	async function remove() {
		busy = true;
		try {
			await api.deleteEvent(event.id);
			draft.discard();
			await goto(resolve('/events'));
		} catch (caught) {
			await failed(caught);
		} finally {
			busy = false;
			asking = null;
		}
	}

	const id = $props.id();
</script>

<svelte:window
	onoffline={() => (online = false)}
	ononline={() => (online = true)}
	onkeydown={saveKey}
/>

{#if !online}<p class="warning" role="status">{m.ses_offline()}</p>{/if}
<p class="status">{m.ev_draft()}</p>

<form onsubmit={submit} novalidate bind:this={form}>
	<section aria-label={m.ev_details()}>
		<Details
			{lists}
			name={values.name}
			date={values.date}
			place={values.place}
			facility={values.facility}
			{people}
			{suggestions}
			lines={used}
			{error}
			onchange={(part) =>
				set({
					...(part.name === undefined ? {} : { name: part.name }),
					...(part.date === undefined ? {} : { date: part.date }),
					...(part.people === undefined ? {} : { people: JSON.stringify(part.people) })
				})}
			onplace={place}
			{reload}
		/>
		<div class="area">
			<label for="{id}-note">{m.items_optional({ label: m.ses_note() })}</label>
			<textarea id="{id}-note" rows="2" maxlength={2000} bind:value={draft.values.note}></textarea>
		</div>
	</section>

	<section aria-labelledby="{id}-shooting">
		<h2 id="{id}-shooting">{m.ev_shooting()}</h2>
		{#each event.sessions as session (session.id)}
			<div class="entry">
				<div class="top-line">
					<a class="link name" href={resolve('/sessions/[id]', { id: session.id })}>
						{formatDate(session.date)}
					</a>
					<span class="muted">
						{m.ses_summary({
							lines: lineCount(session.lines),
							shots: formatCount(session.shots)
						})}
					</span>
					<Button variant="tinted" onclick={() => shots(session.id)}>{m.ev_edit_shots()}</Button>
				</div>
			</div>
		{/each}
		<div class="actions">
			<Button
				variant={event.sessions.length === 0 ? 'filled' : 'plain'}
				onclick={() => shots(null)}
			>
				{event.sessions.length === 0 ? m.ses_new() : m.ev_more_shots()}
			</Button>
		</div>
	</section>

	{#if event.prep_rates.length > 0}
		<section aria-labelledby="{id}-prep">
			<h2 id="{id}-prep">{m.ev_preparation()}</h2>
			<label class="check">
				<input
					type="checkbox"
					checked={values.include === '1'}
					onchange={(e) => set({ include: e.currentTarget.checked ? '1' : '' })}
				/>
				<span>{m.ev_include_self()}</span>
			</label>
			<p class="hint">{m.ev_include_self_hint()}</p>
			<div class="line">
				{#each event.prep_rates as rate (rate.item_id)}
					<NumberInput
						label={weaponName(rate.item_id)}
						decimals={2}
						unit="CHF"
						error={error(`prep_rates.${rate.item_id}`)}
						bind:value={
							() => rates[rate.item_id] ?? rappenText(rate.rate_rappen),
							(v) => set({ rates: JSON.stringify({ ...rates, [rate.item_id]: v }) })
						}
					/>
				{/each}
			</div>
		</section>
	{/if}

	<Costs
		title={m.ev_services()}
		section="service"
		{costs}
		{people}
		{error}
		onchange={(next) => set({ costs: JSON.stringify(next) })}
	/>
	<Costs
		title={m.ev_other()}
		section="other"
		{costs}
		{people}
		{error}
		onchange={(next) => set({ costs: JSON.stringify(next) })}
	/>

	{#if unpriced.length > 0}
		<section aria-labelledby="{id}-prices">
			<h2 id="{id}-prices">{m.ev_without_price()}</h2>
			<p class="hint">{m.ev_without_price_hint()}</p>
			<div class="line">
				{#each unpriced as box (box.box_id)}
					<NumberInput
						label={m.ev_price_for({ box: boxLabel(box) })}
						decimals={2}
						unit="CHF"
						error={error(`box_prices.${box.box_id}`)}
						bind:value={
							() => prices[box.box_id] ?? '',
							(v) => set({ prices: JSON.stringify({ ...prices, [box.box_id]: v }) })
						}
					/>
				{/each}
			</div>
		</section>
	{/if}

	<section aria-labelledby="{id}-result">
		<h2 id="{id}-result">{m.ev_result()}</h2>
		{#if event.settlement_error}
			<p class="warning" role="alert">{m.ev_settlement_error()}</p>
		{:else if table}
			{#if draft.changed}<p class="muted">{m.ev_preview()}</p>{/if}
			{#if view && view.unallocated > 0}
				<p class="warning" role="status">
					{m.ev_unallocated({ count: formatCount(view.unallocated) })}
				</p>
			{/if}
			<Result {table} {names} />
		{/if}
	</section>

	{#if notice && !draft.changed}<p class="notice" role="status">{notice}</p>{/if}
	{#if message}<p class="error" role="alert">{message}</p>{/if}
	{#if draft.changed}
		<div class="actions">
			<Button variant="plain" onclick={() => draft.discard()}>{m.ses_discard()}</Button>
		</div>
	{/if}

	{#if asking}
		<div class="warning" role="alert">
			<p>{asking === 'finalise' ? m.ev_finalise_confirm() : m.ev_delete_confirm()}</p>
			<div class="actions">
				<Button variant="tinted" onclick={() => (asking = null)}>{m.action_cancel()}</Button>
				{#if asking === 'finalise'}
					<Button disabled={busy} onclick={finalise}>{m.ev_finalise()}</Button>
				{:else}
					<Button variant="danger" disabled={busy} onclick={remove}>{m.ev_delete()}</Button>
				{/if}
			</div>
		</div>
	{/if}

	<div class="bar">
		<Button type="submit" disabled={busy || !draft.changed}>{m.items_save()}</Button>
		{#if event.sessions.length > 0 || event.cost_lines.length > 0}
			<Button
				variant="outline"
				disabled={busy || draft.changed || !view?.complete}
				onclick={() => (asking = 'finalise')}
			>
				{m.ev_finalise()}
			</Button>
		{/if}
	</div>
	{#if draft.changed}
		<p class="hint">{m.ev_save_first()}</p>
	{:else if view && !view.complete}
		<p class="hint">{m.ev_incomplete()}</p>
	{/if}
	{#if event.sessions.length === 0}
		<div class="actions">
			<Button variant="danger" onclick={() => (asking = 'delete')}>{m.ev_delete()}</Button>
		</div>
	{/if}
</form>
