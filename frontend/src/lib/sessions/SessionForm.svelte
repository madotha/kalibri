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
	import { Button, DateInput, EditableTable, TextField } from '#lib/ui/index.ts';
	import BoxChoice from './BoxChoice.svelte';
	import { boxesOf } from './choices.ts';
	import { desk } from './desk.ts';
	import {
		changed,
		copyLines,
		emptyLine,
		fixShortage,
		isBlank,
		isSaved,
		lastThere,
		lastUsed,
		LINES_MAX,
		newId,
		nextLine,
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
	import LineRow from './LineRow.svelte';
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
		/** `next`: the form stays, for the next session (desktop). */
		onsaved: (saved: RangeSession, next: boolean) => Promise<void>;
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
	 *
	 * On a wide window the lines are a table for the keyboard (3.2), else cards: the same draft and the same rules, so a
	 * window that changes its width keeps what is typed.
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
		let defective = 0;
		let cost = 0;
		let withoutPrice = false;
		lines.forEach((line, index) => {
			shots += countOf(line.shots) ?? 0;
			defective += countOf(line.defective) ?? 0;
			cost += previews[index]?.cost ?? 0;
			withoutPrice ||= previews[index]?.withoutPrice ?? false;
		});
		return { shots, defective, cost, withoutPrice };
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
	let table = $state<ReturnType<typeof EditableTable<LineValues>>>();
	let dateField = $state<ReturnType<typeof DateInput>>();

	async function addLine(line: LineValues = emptyLine(), after = lines.length - 1) {
		setLines([...lines.slice(0, after + 1), line, ...lines.slice(after + 1)]);
		await tick();
		if (desk.current) return table?.focusRow(after + 1);
		const card = form?.querySelectorAll('section.card')[after + 1];
		card?.scrollIntoView({ block: 'start' });
	}

	/** Enter in the last row: a new one with the same weapon. An empty row gets no follower. */
	function nextRow() {
		const above = lines[lines.length - 1];
		if (lines.length < LINES_MAX && !isBlank(above)) void addLine(nextLine(above));
	}

	/** The last line stays, emptied. */
	function removeLine(index: number) {
		setLines(lines.length > 1 ? lines.filter((_, i) => i !== index) : [emptyLine()]);
		errors = {};
	}

	/** The rows with "Schachteln wählen" open, by the line's key. */
	let opened = $state<Record<string, boolean>>({});
	const boxesOpen = (line: LineValues, index: number) =>
		boxesOf(stock, line.ammo).length > 0 &&
		(opened[line.key] ??
			(Object.values(line.chosen).some((typed) => typed.trim() !== '') ||
				error(`lines[${index}].boxes`) !== undefined));

	async function choose(index: number) {
		const line = lines[index];
		const open = !boxesOpen(line, index);
		if (boxesOf(stock, line.ammo).length === 0) return;
		opened[line.key] = open;
		await tick();
		if (!open) return table?.focusRow(index, 'shots');
		const below = form?.querySelectorAll('table > tbody')[index];
		below?.querySelector<HTMLInputElement>('tr + tr input')?.focus();
	}

	/** The rows with the fields for defective rounds shown by hand, by the line's key. */
	let defectRows = $state<Record<string, boolean>>({});
	const defectsShown = (line: LineValues, index: number) =>
		(defectRows[line.key] ?? false) ||
		line.defective !== '' ||
		line.cause !== '' ||
		error(`lines[${index}].defective`) !== undefined ||
		error(`lines[${index}].defect_cause`) !== undefined;

	/** Shows the fields for defective rounds of a row and puts the focus into the count. */
	async function defects(index: number) {
		defectRows[lines[index].key] = true;
		await tick();
		const row = form?.querySelectorAll('table > tbody')[index];
		row?.querySelectorAll<HTMLInputElement>('[data-col="shots"] input')[1]?.focus();
	}

	/**
	 * Alt with S opens the boxes, with C marks "ungefähr", with V shows the defective rounds; by the key's place, as
	 * Option types other letters.
	 */
	function shortcut(event: KeyboardEvent, index: number): boolean {
		// Escape below the row closes the boxes again.
		if (event.key === 'Escape' && !(event.target as Element).closest('[data-col]')) {
			void choose(index);
			return true;
		}
		if (!event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return false;
		if (event.code === 'KeyS') void choose(index);
		else if (event.code === 'KeyC')
			change(index, changed(lines[index], { approximate: !lines[index].approximate }));
		else if (event.code === 'KeyV') void defects(index);
		else return false;
		return true;
	}

	/** Ctrl or ⌘ with Enter saves from anywhere in the form; with Shift, and goes on to the next session. */
	function saveKey(event: KeyboardEvent) {
		if (event.key !== 'Enter' || !(event.ctrlKey || event.metaKey)) return;
		if (!form?.contains(event.target as Node)) return;
		event.preventDefault();
		const next = event.shiftKey && !session && desk.current;
		form.requestSubmit(
			form.querySelector<HTMLButtonElement>(`button[type="submit"][value="${next ? 'next' : ''}"]`)
		);
	}

	// Typing starts with the day.
	onMount(() => {
		if (desk.current && !session) dateField?.focus();
	});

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
		const next = event.submitter?.getAttribute('value') === 'next';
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
				// Place and facility stay for the next one, and the day, to step on from it.
				draft.saved(
					next
						? {
								...start(),
								date: saved.date,
								place: saved.place_id ?? '',
								facility: saved.facility_id ?? '',
								lines: JSON.stringify([emptyLine()])
							}
						: start()
				);
				opened = {};
				defectRows = {};
				await onsaved(saved, next);
				if (next) {
					await tick();
					dateField?.focus();
				}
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

	const columns = $derived([
		{ key: 'weapon', label: m.ses_weapon(), width: 'mid' as const },
		{ key: 'ammo', label: m.ses_ammo(), width: 'wide' as const },
		{ key: 'shots', label: m.ses_shots(), width: 'narrow' as const },
		{ key: 'note', label: m.ses_note(), width: 'mid' as const },
		{ key: 'boxes', label: m.ses_boxes(), width: 'mid' as const },
		{ key: 'tools', label: m.ses_actions(), width: 'tools' as const }
	]);

	const id = $props.id();
</script>

<svelte:window
	onoffline={() => (online = false)}
	ononline={() => (online = true)}
	onkeydown={saveKey}
/>

{#if !online}<p class="warning" role="status">{m.ses_offline()}</p>{/if}
{#if session?.history}<p class="past">{m.ses_history()}</p>{/if}

<form onsubmit={submit} novalidate bind:this={form}>
	<section class={{ head: desk.current }} aria-label={m.ses_date()}>
		{#if desk.current}
			<DateInput
				bind:this={dateField}
				label={m.ses_date()}
				today={today()}
				hint={m.ses_date_hint()}
				bind:value={values.date}
				error={error('date')}
			/>
		{:else}
			<TextField label={m.ses_date()} type="date" bind:value={values.date} error={error('date')} />
		{/if}
		<PlacePicker
			keyboard={desk.current}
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

	{#if desk.current}
		<EditableTable
			bind:this={table}
			label={m.ses_table()}
			hint={m.ses_keys()}
			{columns}
			rows={lines}
			rowLabel={(index) => m.ses_line({ number: String(index + 1) })}
			hasDetail={boxesOpen}
			onadd={nextRow}
			onremove={removeLine}
			onshortcut={shortcut}
		>
			{#snippet cells(line, index)}
				<LineRow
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
					choosing={boxesOpen(line, index)}
					onchoose={() => choose(index)}
					defects={defectsShown(line, index)}
					ondefects={() => defects(index)}
					onremove={() => removeLine(index)}
				/>
			{/snippet}
			{#snippet detail(line, index)}
				<div
					class="stack"
					role="group"
					aria-label={m.ses_choose_line({ number: String(index + 1) })}
				>
					<BoxChoice
						{line}
						{stock}
						boxes={boxesOf(stock, line.ammo)}
						rounds={roundsOf(line, types)}
						error={error(`lines[${index}].boxes`)}
						onchosen={(chosen) => change(index, changed(line, { chosen }))}
					/>
				</div>
			{/snippet}
		</EditableTable>
		{#if lines.length < LINES_MAX}
			<div class="actions">
				<Button variant="tinted" onclick={() => addLine(nextLine(lines[lines.length - 1]))}>
					{m.ses_line_add()}
				</Button>
			</div>
		{/if}
	{:else}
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
				onremove={lines.length > 1 ? () => removeLine(index) : undefined}
			/>
		{/each}
		{#if lines.length < LINES_MAX}
			<Button variant="tinted" onclick={() => addLine()}>{m.ses_line_add()}</Button>
		{/if}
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
			{#if totals.defective > 0}
				<span>· {m.ses_defective_count({ count: formatCount(totals.defective) })}</span>
			{/if}
			{#if totals.withoutPrice && !discreet.on}
				<span class="muted">({m.ses_without_price()})</span>
			{/if}
		</p>
		<Button type="submit" value="" disabled={busy}>{m.items_save()}</Button>
		{#if desk.current && !session}
			<Button type="submit" value="next" variant="outline" disabled={busy}>
				{m.ses_save_next()}
			</Button>
		{/if}
		<Button variant="plain" onclick={oncancel}>{m.action_back()}</Button>
	</div>
</form>

<ShortageDialog {shortage} onfix={fix} oncancel={() => (asking = false)} />

<style>
	/* Date, place and facility in one row. */
	form > section.head {
		flex-direction: row;
		flex-wrap: wrap;
		align-items: flex-start;
	}
	.head > :global(*) {
		flex: 0 1 16rem;
	}
	.head > :global(button) {
		flex: none;
		margin-top: 1.5rem;
	}
	.past {
		color: var(--muted);
		font-size: var(--text-footnote);
	}
	.total {
		flex-basis: 100%;
		margin: 0;
		font-weight: 600;
		font-variant-numeric: tabular-nums;
	}
</style>
