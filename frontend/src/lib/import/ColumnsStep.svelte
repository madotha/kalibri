<script lang="ts">
	import { m } from '#lib/paraglide/messages.js';
	import { Button, TextField } from '#lib/ui/index.ts';
	import { fieldLabel, kindLabel } from './messages.ts';
	import {
		columnLetter,
		columnProblems,
		FIELDS,
		headerRowOf,
		proposedColumns,
		sheetsToImport,
		type SheetState
	} from './plan.ts';
	import Select from './Select.svelte';
	import type { Wizard } from './wizard.svelte.ts';

	let { wizard, onnext }: { wizard: Wizard; onnext: () => void } = $props();

	const info = (sheet: number) => wizard.info!.sheets[sheet];
	const sheets = $derived(sheetsToImport(wizard.sheets));
	const complete = $derived(
		sheets.every((state) => {
			const { missing, twice } = columnProblems(state);
			return (
				missing.length === 0 && twice.length === 0 && headerRowOf(state, info(state.sheet)) !== null
			);
		})
	);

	function setHeaderRow(state: SheetState, typed: string) {
		state.headerRow = typed;
		const row = headerRowOf(state, info(state.sheet));
		if (row !== null) state.columns = proposedColumns(info(state.sheet), state.kind, row);
		state.excluded = [];
		state.again = [];
	}

	function headerOf(state: SheetState, column: number): string {
		const sheet = info(state.sheet);
		if (headerRowOf(state, sheet) !== sheet.header_row) return '';
		return sheet.headers.find((h) => h.column === column)?.header ?? '';
	}

	const columnName = (state: SheetState, column: number): string => {
		const header = headerOf(state, column);
		return header
			? m.imp_column_named({ letter: columnLetter(column), header })
			: m.imp_column({ letter: columnLetter(column) });
	};
</script>

<p class="imp-muted">{m.imp_columns_intro()}</p>
{#if wizard.restored}<p class="imp-ok" role="status">{m.imp_restored()}</p>{/if}
{#each sheets as state (state.sheet)}
	{const problems = $derived(columnProblems(state))}
	{const sheet = $derived(info(state.sheet))}
	{const kind = $derived(state.kind === 'skip' ? 'items' : state.kind)}
	<section aria-labelledby="columns-{state.sheet}">
		<h3 id="columns-{state.sheet}">{state.name}: {kindLabel(state.kind)}</h3>
		<TextField
			label={m.imp_header_row({ name: state.name })}
			inputmode="numeric"
			autocomplete="off"
			bind:value={() => state.headerRow, (typed) => setHeaderRow(state, typed)}
			error={headerRowOf(state, sheet) === null ? m.imp_e_header_row() : undefined}
			hint={headerRowOf(state, sheet) === sheet.header_row
				? undefined
				: m.imp_header_row_other({ row: sheet.header_row ?? 1 })}
		/>
		<div class="columns">
			{#each state.columns as field, column (column)}
				<Select
					label={columnName(state, column)}
					value={field}
					options={[
						{ value: '', label: m.imp_column_skip() },
						...FIELDS[kind].map((value) => ({ value, label: fieldLabel(value, kind) }))
					]}
					onchange={(next) => (state.columns[column] = next as typeof field)}
					error={field !== '' && problems.twice.includes(field) ? m.imp_field_twice() : undefined}
				/>
			{/each}
		</div>
		{#if problems.missing.length > 0}
			<p class="imp-error" role="status">
				{m.imp_fields_missing({
					fields: problems.missing.map((f) => fieldLabel(f, kind)).join(', ')
				})}
			</p>
		{/if}
	</section>
{/each}
<div class="imp-actions">
	<Button onclick={onnext} disabled={!complete || wizard.busy}>{m.action_continue()}</Button>
	<Button variant="tinted" onclick={() => (wizard.step = 'sheets')}>{m.imp_previous()}</Button>
	<Button variant="plain" onclick={() => wizard.cancel()}>{m.imp_cancel()}</Button>
</div>

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.columns {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 14rem), 1fr));
		gap: var(--space-3);
	}
</style>
