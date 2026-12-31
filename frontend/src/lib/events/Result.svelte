<script lang="ts">
	import { discreet, HIDDEN } from '#lib/discreet.svelte.ts';
	import { formatCount, formatMoney } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { desk } from '#lib/sessions/desk.ts';
	import type { SectionKind, Table } from './model.ts';

	interface Props {
		table: Table;
		/** The names of the columns, in their order. */
		names: string[];
	}

	let { table, names }: Props = $props();

	/**
	 * The settlement: lines × participants on a wide window, on a phone one card per participant (a table of four
	 * people does not fit 360 px).
	 */
	const money = (rappen: number) => (discreet.on ? HIDDEN : formatMoney(rappen));
	const count = (shots: number) => (discreet.on ? HIDDEN : formatCount(shots));
	const TITLES: Record<SectionKind, () => string> = {
		ammunition: m.ev_ammunition,
		preparation: m.ev_preparation,
		services: m.ev_services,
		other: m.ev_other
	};
</script>

{#if desk.current}
	<div class="scroll">
		<table aria-label={m.ev_result()}>
			<thead>
				<tr>
					<th scope="col">{m.ev_line()}</th>
					<th scope="col" class="amount">{m.ev_total()}</th>
					{#each names as name, p (p)}<th scope="col" class="amount">{name}</th>{/each}
				</tr>
				<tr>
					<th scope="row">{m.ses_shots()}</th>
					<td class="amount">{count(table.shots.reduce((a, b) => a + b, 0))}</td>
					{#each table.shots as shots, p (p)}<td class="amount">{count(shots)}</td>{/each}
				</tr>
			</thead>
			{#each table.sections as section (section.kind)}
				<tbody>
					<tr class="section">
						<th scope="colgroup" colspan={names.length + 2}>{TITLES[section.kind]()}</th>
					</tr>
					{#each section.rows as row (row.key)}
						<tr class={{ wrong: row.error }}>
							<th scope="row">
								{row.label}{#if row.error}
									· {m.ev_nobody()}{/if}
							</th>
							<td class="amount">{money(row.total)}</td>
							{#each row.shares as share, p (p)}<td class="amount">{money(share)}</td>{/each}
						</tr>
					{/each}
					<tr class="sum">
						<th scope="row">{m.ev_subtotal({ section: TITLES[section.kind]() })}</th>
						<td class="amount">{money(section.subtotal.total)}</td>
						{#each section.subtotal.shares as share, p (p)}
							<td class="amount">{money(share)}</td>
						{/each}
					</tr>
				</tbody>
			{/each}
			<tfoot>
				<tr>
					<th scope="row">{m.ev_total()}</th>
					<td class="amount">{money(table.total.total)}</td>
					{#each table.total.shares as share, p (p)}<td class="amount">{money(share)}</td>{/each}
				</tr>
			</tfoot>
		</table>
	</div>
{:else}
	{#each names as name, p (p)}
		<section class="card" aria-label={name}>
			<h3>{name}</h3>
			<p class="muted">{m.ev_shots_count({ shots: count(table.shots[p] ?? 0) })}</p>
			<dl>
				{#each table.sections as section (section.kind)}
					{#each section.rows as row (row.key)}
						{#if row.shares[p] !== 0 || row.error}
							<dt>{row.label}{row.error ? ` · ${m.ev_nobody()}` : ''}</dt>
							<dd>{money(row.shares[p])}</dd>
						{/if}
					{/each}
					<dt class="sum">{m.ev_subtotal({ section: TITLES[section.kind]() })}</dt>
					<dd class="sum">{money(section.subtotal.shares[p])}</dd>
				{/each}
				<dt class="total">{m.ev_total()}</dt>
				<dd class="total">{money(table.total.shares[p] ?? 0)}</dd>
			</dl>
		</section>
	{/each}
	<p><strong>{m.ev_total_all({ amount: money(table.total.total) })}</strong></p>
{/if}
<p class={table.checksum === 0 ? 'muted' : 'warning'} role="status">
	{m.ev_checksum({ amount: money(table.checksum) })}
</p>

<style>
	.scroll {
		overflow-x: auto;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		background: var(--surface);
	}
	th,
	td {
		padding: var(--space-1) var(--space-2);
		border: 1px solid var(--border);
		text-align: start;
		vertical-align: top;
		font-weight: 400;
	}
	thead tr:first-child th,
	.section th,
	.sum > *,
	tfoot tr > * {
		font-weight: 600;
	}
	.section th {
		background: var(--surface2);
	}
	.amount {
		text-align: end;
		white-space: nowrap;
		font-variant-numeric: tabular-nums;
	}
	.wrong {
		color: var(--danger);
	}
	dl {
		grid-template-columns: minmax(0, 1fr) auto;
	}
	dd {
		text-align: end;
	}
	.sum,
	.total {
		font-weight: 600;
	}
	dt.total {
		color: var(--text);
		font-size: var(--text-body);
	}
</style>
