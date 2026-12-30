<script lang="ts">
	import { untrack } from 'svelte';
	import type { RowPreview, SheetKind } from '#lib/api/client.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { formatCount } from '#lib/number.ts';
	import { Button, ChoiceGroup } from '#lib/ui/index.ts';
	import { fieldLabel, problemMessage, shownValue } from './messages.ts';
	import { FIELDS, openDuplicates } from './plan.ts';
	import type { Wizard } from './wizard.svelte.ts';

	let { wizard }: { wizard: Wizard } = $props();

	/** Rows shown at once; a file has a few hundred. */
	const PAGE = 50;

	const preview = $derived(wizard.preview!);
	const all = $derived(
		preview.sheets.flatMap((sheet) => sheet.rows.map((row) => ({ sheet, row })))
	);
	type Show = 'problems' | 'all' | 'before' | 'excluded';
	const matches: Record<Show, (row: RowPreview) => boolean> = {
		problems: (row) => row.problems.length > 0,
		all: () => true,
		before: (row) => row.status === 'imported_before',
		excluded: (row) => row.status === 'excluded'
	};
	// What needs a look first; else everything.
	let show = $state<string>(
		untrack(() =>
			wizard.preview!.sheets.some((s) => s.rows.some((r) => r.problems.length > 0))
				? 'problems'
				: 'all'
		)
	);
	let limit = $state(PAGE);
	const shown = $derived(all.filter(({ row }) => matches[show as Show](row)));
	const open = $derived(openDuplicates(preview));

	const summary = (row: RowPreview, kind: SheetKind) =>
		FIELDS[kind]
			.filter((field) => row.values[field] !== undefined)
			.map((field) => `${fieldLabel(field, kind)}: ${shownValue(field, row.values[field])}`)
			.concat(row.sensitive.map((field) => m.imp_has_value({ field: fieldLabel(field, kind) })))
			.join(' · ');

	const statusText = (row: RowPreview) =>
		({
			new: m.imp_s_new,
			imported_before: m.imp_s_before,
			excluded: m.imp_s_excluded,
			error: m.imp_s_error
		})[row.status]();
</script>

<p class="imp-muted">{m.imp_preview_intro()}</p>
<dl class="counts">
	<div>
		<dt>{m.imp_c_new()}</dt>
		<dd>{formatCount(preview.counts.new)}</dd>
	</div>
	<div>
		<dt>{m.imp_c_before()}</dt>
		<dd>{formatCount(preview.counts.imported_before)}</dd>
	</div>
	<div>
		<dt>{m.imp_c_excluded()}</dt>
		<dd>{formatCount(preview.counts.excluded)}</dd>
	</div>
	<div>
		<dt>{m.imp_c_errors()}</dt>
		<dd>{formatCount(preview.counts.errors)}</dd>
	</div>
	<div>
		<dt>{m.imp_c_warnings()}</dt>
		<dd>{formatCount(preview.counts.warnings)}</dd>
	</div>
	{#if preview.sessions > 0}
		<div>
			<dt>{m.imp_c_sessions()}</dt>
			<dd>{formatCount(preview.sessions)}</dd>
		</div>
	{/if}
</dl>

{#if open > 0}
	<p class="imp-warn" role="status">{m.imp_e_duplicate_numbers()}</p>
{:else if preview.counts.errors > 0}
	<p class="imp-warn" role="status">{m.imp_e_rows()}</p>
{:else if preview.counts.new === 0}
	<p class="imp-warn" role="status">{m.imp_e_nothing()}</p>
{/if}

<ChoiceGroup
	label={m.imp_show()}
	options={[
		{ value: 'problems', label: m.imp_show_problems() },
		{ value: 'all', label: m.imp_show_all() },
		{ value: 'before', label: m.imp_show_before() },
		{ value: 'excluded', label: m.imp_show_excluded() }
	]}
	bind:value={
		() => show,
		(value) => {
			show = value;
			limit = PAGE;
		}
	}
/>
{#if shown.length === 0}<p class="imp-muted">{m.imp_show_none()}</p>{/if}
<ul class="imp-cards">
	{#each shown.slice(0, limit) as { sheet, row } (`${sheet.sheet}:${row.row}`)}
		<li>
			<h3>{m.imp_row({ sheet: sheet.name, row: row.row })}: {statusText(row)}</h3>
			<p class="imp-muted">
				{summary(row, sheet.kind)}
				{#if row.box_no != null}· {m.imp_gets_number({ number: row.box_no })}{/if}
			</p>
			{#each row.problems as problem, i (i)}
				<p class={problem.severity === 'error' ? 'imp-error' : 'imp-warn'}>
					{problemMessage(problem, sheet.kind)}
				</p>
			{/each}
			<label class="imp-check">
				{#if row.status === 'imported_before'}
					<input
						type="checkbox"
						checked={false}
						onchange={(event) =>
							wizard.include(sheet.sheet, row.row, event.currentTarget.checked, true)}
					/>
					<span>{m.imp_again({ row: row.row })}</span>
				{:else}
					<input
						type="checkbox"
						checked={row.status !== 'excluded'}
						onchange={(event) => wizard.include(sheet.sheet, row.row, event.currentTarget.checked)}
					/>
					<span>{m.imp_include({ row: row.row })}</span>
				{/if}
			</label>
		</li>
	{/each}
</ul>
{#if shown.length > limit}
	<Button variant="tinted" onclick={() => (limit += PAGE)}>
		{m.imp_more({ count: formatCount(shown.length - limit) })}
	</Button>
{/if}

<div class="imp-actions">
	<Button onclick={() => wizard.commit()} disabled={!preview.ready || wizard.busy || wizard.stale}>
		{m.imp_commit()}
	</Button>
	<Button
		variant="tinted"
		onclick={() =>
			(wizard.step =
				preview.weapons.length + preview.ammo.length > 0
					? 'matching'
					: preview.products.length > 0
						? 'products'
						: 'lists')}
	>
		{m.imp_previous()}
	</Button>
	<Button variant="plain" onclick={() => wizard.cancel()}>{m.imp_cancel()}</Button>
</div>

<style>
	.counts {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(8rem, 1fr));
		gap: var(--space-2);
		margin: 0;
	}
	.counts div {
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-control);
		background: var(--surface2);
	}
	dt {
		font-size: var(--text-footnote);
		color: var(--muted);
	}
	dd {
		margin: 0;
		font-size: var(--text-title);
		font-variant-numeric: tabular-nums;
	}
</style>
