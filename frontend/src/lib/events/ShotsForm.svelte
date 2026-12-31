<script lang="ts">
	import { tick, untrack } from 'svelte';
	import {
		api,
		failureOf,
		fieldErrors,
		type AmmoBox,
		type AmmoType,
		type Event,
		type Item,
		type Lists,
		type RangeSession,
		type SessionInput,
		type SessionSummary
	} from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { failureHere } from '#lib/ammo/fail.ts';
	import { countOf } from '#lib/ammo/view.ts';
	import { FormDraft } from '#lib/draft.svelte.ts';
	import { formatCount } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { desk } from '#lib/sessions/desk.ts';
	import {
		isSaved,
		lastUsed,
		LINES_MAX,
		newId,
		preview,
		stockBoxes,
		type SessionValues
	} from '#lib/sessions/form.ts';
	import { Button, EditableTable, NumberInput, Stepper, TextField } from '#lib/ui/index.ts';
	import RowFields from './RowFields.svelte';
	import {
		cellOf,
		emptyRow,
		expand,
		fieldAt,
		nextRow,
		readRows,
		sessionRows,
		shotsInput,
		type Cell,
		type ShotRow
	} from './shots.ts';
	import { personName } from './view.ts';

	interface Props {
		event: Event;
		lists: Lists;
		weapons: Item[];
		types: AmmoType[];
		boxes: AmmoBox[];
		sessions: SessionSummary[];
		/** The event's session that is edited; null for a new one. */
		session: RangeSession | null;
		userId: string;
		reload: () => Promise<void>;
		onsaved: () => Promise<void>;
	}

	let { event, lists, weapons, types, boxes, sessions, session, userId, reload, onsaved }: Props =
		$props();

	/**
	 * The shots of an event (concept/flows.md 4, step 3): the matrix of the old sheet with a column per participant on a
	 * wide window, a card per weapon and ammunition with a stepper per participant on a phone. Saved as one session of
	 * the event, whose day and place are the event's; booked like every session.
	 */
	const start = (): SessionValues & { rows: string } =>
		untrack(() => ({
			version: String(session?.version ?? 0),
			date: session?.date ?? event.date,
			place: session ? (session.place_id ?? '') : (event.place_id ?? ''),
			facility: session ? (session.facility_id ?? '') : (event.facility_id ?? ''),
			note: session?.note ?? '',
			lines: '',
			rows: JSON.stringify(session ? sessionRows(session, types) : [emptyRow('first')]),
			client_id: ''
		}));
	const draft = new FormDraft(
		untrack(() => userId),
		untrack(() => `event-shots.${event.id}.${session?.id ?? 'new'}`),
		start(),
		(stored, initial) => stored.version === initial.version
	);
	const values = $derived(draft.values);
	const rows = $derived(readRows(values.rows));
	const people = $derived(
		event.participants.map((p) => ({
			id: p.id,
			name: personName({ key: p.id, id: p.id, name: p.name ?? '', self: p.is_self })
		}))
	);
	const ids = $derived(people.map((p) => p.id));
	const expanded = $derived(expand(rows, ids, types));
	const previews = $derived(preview(expanded.lines, types, boxes, session));
	const stock = $derived(stockBoxes(boxes, session));
	const recentWeapons = $derived(lastUsed(sessions, 'item_ids'));
	const recentProducts = $derived(lastUsed(sessions, 'ammo_type_ids'));

	/** What a row takes out of which box, and what the stock lacks. */
	const taken = $derived(
		rows.map((_, index) => {
			const byBox: Record<number, number> = {};
			let short = 0;
			expanded.at.forEach((where, i) => {
				if (where.row !== index) return;
				for (const t of previews[i]?.takes ?? [])
					byBox[t.box.boxNo] = (byBox[t.box.boxNo] ?? 0) + t.rounds;
				short += previews[i]?.unallocated ?? 0;
			});
			const text = Object.entries(byBox)
				.map(([number, rounds]) =>
					m.ev_taken({ number: `#${number}`, rounds: formatCount(rounds) })
				)
				.join(', ');
			return { text, short };
		})
	);

	const totals = $derived(
		ids.map((id) => rows.reduce((sum, row) => sum + (countOf(cellOf(row, id).shots) ?? 0), 0))
	);

	const setRows = (next: ShotRow[]) => (values.rows = JSON.stringify(next));
	const change = (index: number, part: Partial<ShotRow>) =>
		setRows(rows.map((row, i) => (i === index ? { ...row, ...part } : row)));
	const changeCell = (index: number, participant: string, part: Partial<Cell>) =>
		change(index, {
			cells: {
				...rows[index].cells,
				[participant]: { ...cellOf(rows[index], participant), ...part }
			}
		});
	/** One cause for the row's defective rounds. */
	const causeOf = (row: ShotRow) =>
		ids.map((id) => cellOf(row, id).cause).find((cause) => cause !== '') ?? '';
	const setCause = (index: number, cause: string) =>
		change(index, {
			cells: Object.fromEntries(
				ids.map((id) => [id, { ...cellOf(rows[index], id), cause }] as const)
			)
		});

	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});

	const error = (index: number, field: string, participant?: string) => {
		const key = participant ? `cells.${participant}.${field}` : field;
		const code = errors[`rows[${index}].${key}`];
		return code ? fieldMessage(field, code) : undefined;
	};

	/** The rows with the fields for defective rounds shown, by the row's key. */
	let defectRows = $state<Record<string, boolean>>({});
	const defectsShown = (row: ShotRow, index: number) =>
		(defectRows[row.key] ?? false) ||
		causeOf(row) !== '' ||
		ids.some((id) => cellOf(row, id).defective !== '' || error(index, 'defective', id)) ||
		ids.some((id) => error(index, 'defect_cause', id));

	const reusable = (row: ShotRow) => types.find((t) => t.id === row.ammo)?.reusable ?? false;

	let form = $state<HTMLFormElement>();
	let table = $state<ReturnType<typeof EditableTable<ShotRow>>>();

	async function addRow(row: ShotRow = emptyRow()) {
		setRows([...rows, row]);
		await tick();
		if (desk.current) table?.focusRow(rows.length - 1);
		else form?.querySelectorAll('section.card')[rows.length - 1]?.scrollIntoView();
	}

	/** Enter in the last row: a new one with the same weapon; an empty row gets no follower. */
	function onEnter() {
		const above = rows[rows.length - 1];
		if (rows.length < LINES_MAX && ids.some((id) => cellOf(above, id).shots !== ''))
			void addRow(nextRow(above));
	}

	function removeRow(index: number) {
		setRows(rows.length > 1 ? rows.filter((_, i) => i !== index) : [emptyRow()]);
		errors = {};
	}

	async function defects(index: number) {
		defectRows[rows[index].key] = true;
		await tick();
		const body = form?.querySelectorAll('table > tbody')[index];
		body?.querySelectorAll<HTMLInputElement>(`[data-col="p-${ids[0]}"] input`)[1]?.focus();
	}

	/** Alt with V shows the defective rounds of the row. */
	function shortcut(e: KeyboardEvent, index: number): boolean {
		if (!e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || e.code !== 'KeyV') return false;
		void defects(index);
		return true;
	}

	function saveKey(e: KeyboardEvent) {
		if (e.key !== 'Enter' || !(e.ctrlKey || e.metaKey) || !form?.contains(e.target as Node)) return;
		e.preventDefault();
		form.requestSubmit();
	}

	/** Creates the session of this draft; a retry of the same draft never makes a second one. */
	async function create(input: SessionInput): Promise<boolean> {
		if (!values.client_id) {
			values.client_id = newId();
			draft.keep();
		}
		const saved = await api.createRangeSession({
			...input,
			event_id: event.id,
			client_id: values.client_id
		});
		const same =
			isSaved(saved, input) &&
			saved.lines.every((l, i) => l.participant_id === input.lines[i]?.participant_id);
		if (same) return true;
		// An earlier try reached the server although its answer did not: the draft as it is now replaces it.
		if (saved.deleted_at) {
			values.client_id = '';
			return create(input);
		}
		if (saved.version === 1) {
			await api.updateRangeSession(saved.id, { ...input, version: saved.version });
			return true;
		}
		message = m.ses_already_saved();
		return false;
	}

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (busy) return;
		const built = shotsInput(rows, ids, types, values);
		errors = built.errors;
		message = '';
		if (Object.keys(built.errors).length > 0) {
			message = built.errors.lines === 'required' ? m.ev_need_shots() : m.items_check_fields();
			return;
		}
		const input: SessionInput = {
			date: values.date,
			place_id: values.place || null,
			facility_id: values.facility || null,
			note: values.note || null,
			lines: built.lines
		};
		busy = true;
		try {
			let done = true;
			if (session)
				await api.updateRangeSession(session.id, { ...input, version: Number(values.version) });
			else done = await create(input);
			if (done) {
				draft.saved(start());
				await onsaved();
			}
		} catch (caught) {
			if (failureOf(caught).kind === 'network') {
				message = m.ses_offline();
				return;
			}
			const failure = await failureHere(caught);
			if (failure) {
				errors = Object.fromEntries(
					Object.entries(fieldErrors(failure)).map(([field, code]) => {
						const match = /^lines\[(\d+)\]\.(.*)$/.exec(field);
						const where = match && built.at[Number(match[1])];
						return [where && match ? fieldAt(where, match[2]) : field, code];
					})
				);
				message = failureMessage(failure) || m.items_check_fields();
				await reload();
			}
		} finally {
			busy = false;
		}
	}

	const columns = $derived([
		{ key: 'weapon', label: m.ses_weapon(), width: 'mid' as const },
		{ key: 'ammo', label: m.ses_ammo(), width: 'wide' as const },
		...people.map((p) => ({ key: `p-${p.id}`, label: p.name, width: 'narrow' as const })),
		{ key: 'box', label: m.ev_box(), width: 'mid' as const },
		{ key: 'tools', label: m.ses_actions(), width: 'tools' as const }
	]);
</script>

<svelte:window onkeydown={saveKey} />

{#snippet extras(row: ShotRow, index: number, person: { id: string; name: string })}
	{const cell = $derived(cellOf(row, person.id))}
	{#if reusable(row) || cell.lost !== ''}
		<NumberInput
			label={m.ev_lost_of({ name: person.name })}
			mode="numeric"
			decimals={0}
			error={error(index, 'consumed', person.id)}
			bind:value={() => cell.lost, (v) => changeCell(index, person.id, { lost: v })}
		/>
	{/if}
	{#if row.ammo === 'foreign'}
		<NumberInput
			label={m.ev_price_of({ name: person.name })}
			decimals={2}
			error={error(index, 'foreign_price_rappen', person.id)}
			bind:value={() => cell.price, (v) => changeCell(index, person.id, { price: v })}
		/>
	{/if}
{/snippet}

{#snippet notes(row: ShotRow, index: number)}
	{#if taken[index].text}
		<p class="muted" role="status">{m.ses_from_boxes({ boxes: taken[index].text })}</p>
	{/if}
	{#if taken[index].short > 0}
		<p class="warning" role="status">
			{m.ev_short({ count: formatCount(taken[index].short) })}
		</p>
	{/if}
	{#if defectsShown(row, index)}
		<TextField
			label={m.items_optional({ label: m.ses_defect_cause() })}
			autocomplete="off"
			maxlength={200}
			bind:value={() => causeOf(row), (v) => setCause(index, v)}
		/>
	{/if}
{/snippet}

<form onsubmit={submit} novalidate bind:this={form}>
	{#if desk.current}
		<div class="scroll">
			<EditableTable
				bind:this={table}
				label={m.ev_matrix()}
				hint={m.ev_keys()}
				{columns}
				{rows}
				rowLabel={(index) => m.ses_line({ number: String(index + 1) })}
				onadd={onEnter}
				onremove={removeRow}
				onshortcut={shortcut}
			>
				{#snippet cells(row, index)}
					{const fields = $derived({
						row,
						lists,
						weapons,
						types,
						stock,
						recentWeapons,
						recentProducts,
						table: true,
						error: (field: string) => error(index, field),
						onchange: (part: Partial<ShotRow>) => change(index, part)
					})}
					<td role="gridcell" data-col="weapon"><RowFields part="weapon" {...fields} /></td>
					<td role="gridcell" data-col="ammo"><RowFields part="ammo" {...fields} /></td>
					{#each people as person (person.id)}
						{const cell = $derived(cellOf(row, person.id))}
						<td role="gridcell" data-col="p-{person.id}">
							<NumberInput
								hideLabel
								label={m.ev_shots_of({ name: person.name })}
								mode="numeric"
								decimals={0}
								error={error(index, 'shots', person.id)}
								bind:value={() => cell.shots, (v) => changeCell(index, person.id, { shots: v })}
							/>
							{#if defectsShown(row, index)}
								<NumberInput
									label={m.ev_defective_of({ name: person.name })}
									mode="numeric"
									decimals={0}
									error={error(index, 'defective', person.id)}
									bind:value={
										() => cell.defective, (v) => changeCell(index, person.id, { defective: v })
									}
								/>
							{/if}
							{@render extras(row, index, person)}
						</td>
					{/each}
					<td role="gridcell" data-col="box">
						<RowFields part="box" {...fields} />
						{@render notes(row, index)}
					</td>
					<td role="gridcell" data-col="tools">
						<div class="tools">
							<Button
								variant="plain"
								tabindex={-1}
								aria-expanded={defectsShown(row, index)}
								aria-label={m.ses_defective_line({ number: String(index + 1) })}
								onclick={() => defects(index)}
							>
								{m.ses_defective_short()}
							</Button>
							<Button
								variant="plain"
								tabindex={-1}
								aria-label={m.ses_line_remove({ number: String(index + 1) })}
								onclick={() => removeRow(index)}
							>
								<span aria-hidden="true">×</span>
							</Button>
						</div>
					</td>
				{/snippet}
			</EditableTable>
		</div>
	{:else}
		{#each rows as row, index (row.key)}
			{const fields = $derived({
				row,
				lists,
				weapons,
				types,
				stock,
				recentWeapons,
				recentProducts,
				error: (field: string) => error(index, field),
				onchange: (part: Partial<ShotRow>) => change(index, part)
			})}
			<section class="card" aria-label={m.ses_line({ number: String(index + 1) })}>
				<h2>{m.ses_line({ number: String(index + 1) })}</h2>
				<RowFields part="weapon" {...fields} />
				<RowFields part="ammo" {...fields} />
				{#each people as person (person.id)}
					{const cell = $derived(cellOf(row, person.id))}
					<Stepper
						label={m.ev_shots_of({ name: person.name })}
						error={error(index, 'shots', person.id)}
						bind:value={() => cell.shots, (v) => changeCell(index, person.id, { shots: v })}
					/>
					{@render extras(row, index, person)}
				{/each}
				<RowFields part="box" {...fields} />
				<details
					open={defectsShown(row, index)}
					ontoggle={(e) => {
						if (e.currentTarget.open) defectRows[row.key] = true;
					}}
				>
					<summary>{m.ses_defective_title()}</summary>
					<div class="stack">
						{#each people as person (person.id)}
							{const cell = $derived(cellOf(row, person.id))}
							<Stepper
								label={m.ev_defective_of({ name: person.name })}
								error={error(index, 'defective', person.id)}
								bind:value={
									() => cell.defective, (v) => changeCell(index, person.id, { defective: v })
								}
							/>
						{/each}
					</div>
				</details>
				{@render notes(row, index)}
				{#if rows.length > 1}
					<div class="actions">
						<Button variant="plain" onclick={() => removeRow(index)}>
							{m.ses_line_remove({ number: String(index + 1) })}
						</Button>
					</div>
				{/if}
			</section>
		{/each}
	{/if}
	{#if rows.length < LINES_MAX}
		<div class="actions">
			<Button variant="tinted" onclick={() => addRow(nextRow(rows[rows.length - 1]))}>
				{m.ses_line_add()}
			</Button>
		</div>
	{/if}

	{#if draft.changed}
		<div class="actions">
			<Button variant="plain" onclick={() => draft.discard()}>{m.ses_discard()}</Button>
		</div>
	{/if}
	{#if message}<p class="error" role="alert">{message}</p>{/if}
	<div class="bar">
		<p class="total" role="status">
			{people
				.map((p, i) => m.ev_person_shots({ name: p.name, shots: formatCount(totals[i]) }))
				.join(' · ')}
		</p>
		<Button type="submit" disabled={busy}>{m.items_save()}</Button>
	</div>
</form>

<style>
	p {
		margin: 0;
		font-size: var(--text-footnote);
	}
	.scroll {
		overflow-x: auto;
	}
	.tools {
		display: flex;
		gap: var(--space-1);
		padding-block: var(--space-1);
	}
	.total {
		flex-basis: 100%;
		font-weight: 600;
		font-variant-numeric: tabular-nums;
	}
</style>
