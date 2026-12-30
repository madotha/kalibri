<script lang="ts">
	import { m } from '#lib/paraglide/messages.js';
	import { formatCount } from '#lib/number.ts';
	import { Button, ChoiceGroup } from '#lib/ui/index.ts';
	import { kindLabel } from './messages.ts';
	import { headerRowOf, proposedColumns, sheetsToImport, type SheetState } from './plan.ts';
	import type { Wizard } from './wizard.svelte.ts';

	let { wizard }: { wizard: Wizard } = $props();

	const info = (sheet: number) => wizard.info!.sheets[sheet];
	const chosen = $derived(sheetsToImport(wizard.sheets).length > 0);

	function setKind(state: SheetState, kind: string) {
		state.kind = kind as SheetState['kind'];
		state.columns = proposedColumns(
			info(state.sheet),
			state.kind,
			headerRowOf(state, info(state.sheet))
		);
		state.excluded = [];
		state.again = [];
	}
</script>

<p class="imp-muted">{m.imp_sheets_intro()}</p>
<ul class="imp-cards">
	{#each wizard.sheets as state (state.sheet)}
		{const sheet = $derived(info(state.sheet))}
		<li>
			<h3>{state.name}</h3>
			{#if sheet.header_row == null}
				<p class="imp-muted">{m.imp_sheet_empty()}</p>
			{:else}
				<p class="imp-muted">
					{m.imp_sheet_size({ rows: formatCount(sheet.rows) })}
					{m.imp_sheet_headers({
						headers: sheet.headers
							.map((h) => h.header)
							.filter(Boolean)
							.join(', ')
					})}
				</p>
				<ChoiceGroup
					label={m.imp_sheet_kind({ name: state.name })}
					options={(['items', 'ammo', 'sessions', 'skip'] as const).map((value) => ({
						value,
						label: kindLabel(value)
					}))}
					bind:value={() => state.kind, (kind) => setKind(state, kind)}
				/>
			{/if}
		</li>
	{/each}
</ul>
{#if !chosen}<p class="imp-muted" role="status">{m.imp_e_no_sheet()}</p>{/if}
<div class="imp-actions">
	<Button
		onclick={() => {
			wizard.message = '';
			wizard.step = 'columns';
		}}
		disabled={!chosen}
	>
		{m.action_continue()}
	</Button>
	<Button variant="tinted" onclick={() => wizard.cancel()}>{m.imp_cancel()}</Button>
</div>
