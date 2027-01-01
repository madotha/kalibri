<script lang="ts" generics="Row extends { key: string }">
	import { tick, type Snippet } from 'svelte';
	import { gridAction } from './grid.ts';

	interface Column {
		/** The `data-col` of the column's cells: up and down stay in it. */
		key: string;
		label: string;
		/** How much room it gets. */
		width: 'wide' | 'mid' | 'narrow' | 'tools';
	}

	interface Props {
		/** The name of the grid. */
		label: string;
		/** What the keys do, shown above and read with the grid. */
		hint: string;
		columns: Column[];
		rows: Row[];
		rowLabel: (index: number) => string;
		/** The cells of a row: one `<td role="gridcell" data-col="…">` per column. */
		cells: Snippet<[Row, number]>;
		/** What opens below a row, over all columns. */
		detail?: Snippet<[Row, number]>;
		hasDetail?: (row: Row, index: number) => boolean;
		/** Enter in the last row: appends a row, or does nothing. */
		onadd: () => void;
		onremove: (index: number) => void;
		/** Keys of the caller, in any field of a row; true when it took the key. */
		onshortcut?: (event: KeyboardEvent, index: number) => boolean;
	}

	let {
		label,
		hint,
		columns,
		rows,
		rowLabel,
		cells,
		detail,
		hasDetail,
		onadd,
		onremove,
		onshortcut
	}: Props = $props();

	/**
	 * A table that is typed into, row by row, without the mouse (concept/flows.md 3.2; an ARIA grid). Every cell holds
	 * its field: Tab moves on as everywhere, the arrows move between cells, Enter goes a row down or adds one, Alt+Shift
	 * with Delete removes the row (grid.ts).
	 */
	const id = $props.id();
	let table = $state<HTMLTableElement>();

	const CONTROLS = 'input, button, select, textarea';
	const rowsOf = () => [...(table?.tBodies ?? [])];
	const controls = (within: Element | null | undefined) =>
		[...(within?.querySelectorAll<HTMLElement>(CONTROLS) ?? [])].filter(
			(element) => !element.matches(':disabled')
		);

	function enter(element: HTMLElement | undefined) {
		if (!element) return;
		element.focus();
		if (element instanceof HTMLInputElement) element.select();
	}

	/** Puts the focus into a row: in the given column, else in its first field. */
	export async function focusRow(index: number, column?: string) {
		await tick();
		const row = rowsOf()[Math.max(0, Math.min(index, rows.length - 1))]?.rows[0];
		const cell = column ? row?.querySelector(`[data-col="${column}"]`) : row;
		enter(controls(cell)[0] ?? controls(row)[0]);
	}

	function keydown(event: KeyboardEvent) {
		if (event.defaultPrevented || event.isComposing) return;
		const target = event.target as HTMLElement;
		const body = target.closest('tbody');
		const index = body ? rowsOf().indexOf(body as HTMLTableSectionElement) : -1;
		if (index < 0) return;
		if (onshortcut?.(event, index)) {
			event.preventDefault();
			return;
		}
		const cell = target.closest<HTMLElement>('[data-col]');
		// Below the row, the fields keep their keys; only Enter must not submit the form.
		if (!cell) {
			if (event.key === 'Enter' && target instanceof HTMLInputElement && !event.ctrlKey) {
				if (!event.metaKey) event.preventDefault();
			}
			return;
		}
		const field = target instanceof HTMLInputElement ? target : null;
		const action = gridAction(event, {
			row: index,
			rows: rows.length,
			text: field
				? {
						start: field.selectionStart ?? 0,
						end: field.selectionEnd ?? 0,
						length: field.value.length
					}
				: null
		});
		if (!action) return;
		event.preventDefault();
		const column = cell.dataset.col;
		if (action.kind === 'row') void focusRow(action.row, column);
		else if (action.kind === 'field') {
			const all = controls(body?.querySelector('tr'));
			enter(all[all.indexOf(target) + action.step]);
		} else if (action.kind === 'add') onadd();
		else if (action.kind === 'remove') {
			onremove(index);
			// After the row below has moved up.
			void tick().then(() => focusRow(index, column));
		}
	}
</script>

<p class="hint" id="{id}-hint">{hint}</p>
<table
	bind:this={table}
	role="grid"
	aria-label={label}
	aria-describedby="{id}-hint"
	onkeydown={keydown}
>
	<colgroup>
		{#each columns as column (column.key)}<col class={column.width} />{/each}
	</colgroup>
	<thead>
		<tr>
			{#each columns as column (column.key)}<th scope="col">{column.label}</th>{/each}
		</tr>
	</thead>
	{#each rows as row, index (row.key)}
		<tbody>
			<tr aria-label={rowLabel(index)}>{@render cells(row, index)}</tr>
			{#if detail && hasDetail?.(row, index)}
				<tr><td role="gridcell" colspan={columns.length}>{@render detail(row, index)}</td></tr>
			{/if}
		</tbody>
	{/each}
</table>

<style>
	.hint {
		margin: 0;
		font-size: var(--text-footnote);
		color: var(--muted);
	}
	table {
		width: 100%;
		table-layout: fixed;
		border-collapse: collapse;
		border: 1px solid var(--border);
		background: var(--surface);
	}
	col.wide {
		width: 24%;
	}
	col.mid {
		width: 18%;
	}
	col.narrow {
		width: 10%;
	}
	col.tools {
		width: 12rem;
	}
	th {
		padding: var(--space-2);
		background: var(--surface2);
		font-size: var(--text-footnote);
		font-weight: 600;
		text-align: start;
	}
	tbody {
		border-top: 1px solid var(--border);
	}
	table :global(td) {
		padding: var(--space-1);
		vertical-align: top;
		overflow-wrap: anywhere;
	}
	/* The label of a button in the last column never breaks inside its word ("defe / kt"). */
	table :global(td[data-col='tools'] button) {
		flex: none;
		white-space: nowrap;
	}
	/* A focused field is not hidden behind the bar that sticks to the bottom. */
	table :global(:is(input, button)) {
		scroll-margin-block: 10rem;
	}
</style>
