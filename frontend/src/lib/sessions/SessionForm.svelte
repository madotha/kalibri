<script lang="ts">
	import { onMount, tick, untrack } from 'svelte';
	import {
		api,
		failureOf,
		fieldErrors,
		type AmmoBox,
		type AmmoType,
		type Item,
		type Lists,
		type RangeSession,
		type SessionInput,
		type SessionSummary
	} from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { failureHere } from '#lib/ammo/fail.ts';
	import { countOf, productName } from '#lib/ammo/view.ts';
	import { discreet } from '#lib/discreet.svelte.ts';
	import { FormDraft } from '#lib/draft.svelte.ts';
	import { today } from '#lib/items/view.ts';
	import PlacePicker from '#lib/lists/PlacePicker.svelte';
	import { formatCount, formatMoney } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button, TextField } from '#lib/ui/index.ts';
	import {
		copyLines,
		emptyLine,
		fixShortage,
		isBlank,
		isSaved,
		lastThere,
		lastUsed,
		LINES_MAX,
		newId,
		preview,
		readLines,
		roundsOf,
		sessionInput,
		sessionLines,
		stockBoxes,
		type Fix,
		type LineValues,
		type SessionValues
	} from './form.ts';
	import LineCard from './LineCard.svelte';
	import ShortageDialog from './ShortageDialog.svelte';

	interface Props {
		lists: Lists;
		/** Weapons of the inventory: own and borrowed, active. */
		weapons: Item[];
		types: AmmoType[];
		boxes: AmmoBox[];
		/** The saved sessions, newest first: for "last used" and "Wie letztes Mal". */
		sessions: SessionSummary[];
		/** The session that is edited; null for a new one. */
		session: RangeSession | null;
		userId: string;
		/** Loads the lists, weapons and stock again; what is typed stays. */
		reload: () => Promise<void>;
		onsaved: (saved: RangeSession) => Promise<void>;
		oncancel: () => void;
	}

	let {
		lists,
		weapons,
		types,
		boxes,
		sessions,
		session,
		userId,
		reload,
		onsaved,
		oncancel
	}: Props = $props();

	/**
	 * The session form (concept/flows.md 3.1): date, place and facility (the last ones at first), lines of weapon,
	 * ammunition and shots with the boxes they will take, and one button that saves it all. Kept as a draft on the
	 * device until it is saved or discarded; without a connection it waits there.
	 */
	const start = (): SessionValues =>
		untrack(() => {
			const last = sessions[0];
			return session
				? {
						version: String(session.version),
						date: session.date,
						place: session.place_id ?? '',
						facility: session.facility_id ?? '',
						note: session.note ?? '',
						lines: JSON.stringify(sessionLines(session, types)),
						client_id: ''
					}
				: {
						version: '0',
						date: today(),
						place: last?.place_id ?? '',
						facility: last?.facility_id ?? '',
						note: '',
						lines: JSON.stringify([emptyLine('first')]),
						client_id: ''
					};
		});
	const draft = new FormDraft(
		untrack(() => userId),
		untrack(() => (session ? `session.${session.id}` : 'session.new')),
		start(),
		// A draft typed over an older version of the session would undo what was saved since.
		(stored, initial) => stored.version === initial.version
	);
	const values = $derived(draft.values);
	const lines = $derived(readLines(values.lines));
	const previews = $derived(preview(lines, types, boxes, session));
	const stock = $derived(stockBoxes(boxes, session));
	const recentWeapons = $derived(lastUsed(sessions, 'item_ids'));
	const recentProducts = $derived(lastUsed(sessions, 'ammo_type_ids'));
	const last = $derived(lastThere(sessions, values.place, values.facility, session?.id));

	const setLines = (next: LineValues[]) => (values.lines = JSON.stringify(next));
	const change = (index: number, line: LineValues) =>
		setLines(lines.map((l, i) => (i === index ? line : l)));

	const totals = $derived.by(() => {
		let shots = 0;
		let cost = 0;
		let withoutPrice = false;
		lines.forEach((line, index) => {
			shots += countOf(line.shots) ?? 0;
			cost += previews[index]?.cost ?? 0;
			withoutPrice ||= previews[index]?.withoutPrice ?? false;
		});
		return { shots, cost, withoutPrice };
	});

	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});
	let online = $state(true);
	onMount(() => (online = navigator.onLine));

	const error = (field: string) =>
		errors[field] ? fieldMessage(field.replace(/^lines\[\d+\]\./, ''), errors[field]) : undefined;

	/** The first line whose shortage was not accepted yet, while the dialog is open. */
	let asking = $state(false);
	const short = $derived(
		lines.findIndex((line, i) => !line.keep && (previews[i]?.unallocated ?? 0) > 0)
	);
	const productOf = (id: string) => {
		const type = types.find((t) => t.id === id);
		return type ? productName(type, lists) : '';
	};
	const shortage = $derived(
		asking && short >= 0
			? {
					number: short + 1,
					product: productOf(lines[short].ammo),
					wanted: roundsOf(lines[short], types) ?? 0,
					unallocated: previews[short]?.unallocated ?? 0
				}
			: null
	);
	function fix(how: Fix) {
		if (!shortage) return;
		setLines(fixShortage(lines, short, how, shortage.unallocated, types, shortage.product));
		// The next one, if there is one; else back to the form, to look at it and save.
		void tick().then(() => (asking = short >= 0));
	}

	let form = $state<HTMLFormElement>();
	async function addLine(line: LineValues = emptyLine(), after = lines.length - 1) {
		setLines([...lines.slice(0, after + 1), line, ...lines.slice(after + 1)]);
		await tick();
		const card = form?.querySelectorAll('section.card')[after + 1];
		card?.scrollIntoView({ block: 'start' });
	}

	async function likeLast() {
		if (!last) return;
		message = '';
		try {
			setLines(copyLines(await api.rangeSession(last.id), weapons, types));
			errors = {};
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure) message = failureMessage(failure);
		}
	}

	/** Creates the session of this draft; a retry of the same draft never makes a second one. */
	async function create(input: SessionInput): Promise<RangeSession | null> {
		if (!values.client_id) {
			values.client_id = newId();
			draft.keep();
		}
		const saved = await api.createRangeSession({ ...input, client_id: values.client_id });
		if (isSaved(saved, input)) return saved;
		// An earlier try reached the server although its answer did not: the draft as it is now replaces it.
		if (saved.deleted_at) {
			values.client_id = '';
			return create(input);
		}
		if (saved.version === 1) {
			return api.updateRangeSession(saved.id, { ...input, version: saved.version });
		}
		message = m.ses_already_saved();
		return null;
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		const built = sessionInput(values, types);
		errors = built.errors;
		message = '';
		if (Object.keys(built.errors).length > 0) {
			message = built.errors.lines ? m.ses_need_line() : m.items_check_fields();
			return;
		}
		if (short >= 0) {
			asking = true;
			return;
		}
		busy = true;
		try {
			const saved = session
				? await api.updateRangeSession(session.id, {
						...built.input,
						version: Number(values.version)
					})
				: await create(built.input);
			if (saved) {
				draft.saved(start());
				await onsaved(saved);
			}
		} catch (caught) {
			if (failureOf(caught).kind === 'network') {
				message = m.ses_offline();
				return;
			}
			const failure = await failureHere(caught);
			if (failure) {
				// The server counts the lines that were sent; the form also has the blank ones.
				errors = Object.fromEntries(
					Object.entries(fieldErrors(failure)).map(([field, code]) => [
						field.replace(/^lines\[(\d+)\]/, (_, i) => `lines[${built.index[Number(i)]}]`),
						code
					])
				);
				message = failureMessage(failure) || m.items_check_fields();
				// The stock may have changed: show what is there now.
				await reload();
			}
		} finally {
			busy = false;
		}
	}

	function cancel() {
		draft.discard();
		oncancel();
	}

	const id = $props.id();
</script>

<svelte:window onoffline={() => (online = false)} ononline={() => (online = true)} />

{#if !online}<p class="warning" role="status">{m.ses_offline()}</p>{/if}

<form onsubmit={submit} novalidate bind:this={form}>
	<section aria-label={m.ses_date()}>
		<TextField label={m.ses_date()} type="date" bind:value={values.date} error={error('date')} />
		<PlacePicker
			places={lists.places}
			facilities={lists.facilities}
			place={values.place || null}
			facility={values.facility || null}
			onpick={(place, facility) => {
				values.place = place ?? '';
				values.facility = facility ?? '';
			}}
			{reload}
		/>
		{#if values.place}
			<Button
				variant="plain"
				onclick={() => {
					values.place = '';
					values.facility = '';
				}}
			>
				{m.items_clear({ label: m.picker_place() })}
			</Button>
		{/if}
		{#if !session && last && lines.every(isBlank)}
			<Button variant="tinted" onclick={likeLast}>{m.ses_like_last()}</Button>
		{/if}
	</section>

	{#each lines as line, index (line.key)}
		<LineCard
			number={index + 1}
			{line}
			{lists}
			{weapons}
			{types}
			{stock}
			{recentWeapons}
			{recentProducts}
			preview={previews[index]}
			error={(field) => error(`lines[${index}].${field}`)}
			onchange={(next) => change(index, next)}
			onduplicate={lines.length < LINES_MAX
				? () => addLine({ ...line, key: newId(), id: '', chosen: {}, keep: false }, index)
				: undefined}
			onremove={lines.length > 1
				? () => {
						setLines(lines.filter((_, i) => i !== index));
						errors = {};
					}
				: undefined}
		/>
	{/each}
	{#if lines.length < LINES_MAX}
		<Button variant="tinted" onclick={() => addLine()}>{m.ses_line_add()}</Button>
	{/if}

	<div class="area">
		<label for="{id}-note">{m.items_optional({ label: m.ses_note() })}</label>
		<textarea id="{id}-note" rows="2" maxlength={2000} bind:value={values.note}></textarea>
	</div>

	{#if draft.changed}
		<Button variant="plain" onclick={cancel}>{m.ses_discard()}</Button>
	{/if}

	{#if message}<p class="error" role="alert">{message}</p>{/if}
	<div class="bar">
		<p class="total" role="status">
			{discreet.on
				? m.ses_total({ shots: formatCount(totals.shots) })
				: m.ses_total_cost({
						shots: formatCount(totals.shots),
						cost: formatMoney(totals.cost)
					})}
			{#if totals.withoutPrice && !discreet.on}
				<span class="muted">({m.ses_without_price()})</span>
			{/if}
		</p>
		<Button type="submit" disabled={busy}>{m.items_save()}</Button>
		<Button variant="plain" onclick={oncancel}>{m.action_back()}</Button>
	</div>
</form>

<ShortageDialog {shortage} onfix={fix} oncancel={() => (asking = false)} />

<style>
	.total {
		flex-basis: 100%;
		margin: 0;
		font-weight: 600;
		font-variant-numeric: tabular-nums;
	}
</style>
