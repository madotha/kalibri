<script lang="ts">
	import type { ProductPreview, RowPreview } from '#lib/api/client.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { formatCount } from '#lib/number.ts';
	import { Button, TextField } from '#lib/ui/index.ts';
	import {
		decisionOf,
		openDuplicates,
		rowKey,
		stillDuplicate,
		usableDescription,
		type DuplicateGroup,
		type RowAction
	} from './plan.ts';
	import { shownValue } from './messages.ts';
	import Select from './Select.svelte';
	import type { Wizard } from './wizard.svelte.ts';

	let { wizard, onnext }: { wizard: Wizard; onnext: () => void } = $props();

	const preview = $derived(wizard.preview!);
	/** Rows where "another product" is chosen but no description typed yet. */
	let moving = $state<Record<string, boolean>>({});
	/** Typed descriptions for another spelling to keep apart, by product and spelling. */
	let apart = $state<Record<string, string>>({});

	const open = $derived(openDuplicates(preview));
	/** Boxes moved to another product that are not part of a duplicate (those are shown there). */
	const moved = $derived(
		Object.values(wizard.boxes).filter(
			(box) =>
				box.description &&
				!wizard.groups.some((g) => g.rows.some((r) => r.sheet === box.sheet && r.row === box.row))
		)
	);

	const rowOf = (sheet: number, row: number): RowPreview | undefined =>
		preview.sheets.find((s) => s.sheet === sheet)?.rows.find((r) => r.row === row);

	function details(row: RowPreview | undefined): string {
		if (!row) return '';
		return [
			row.values.description,
			row.values.purchase_date && shownValue('purchase_date', row.values.purchase_date),
			row.values.vendor,
			row.values.rounds && m.imp_rounds({ rounds: row.values.rounds }),
			row.values.box_no && m.imp_number_in_file({ number: row.values.box_no })
		]
			.filter(Boolean)
			.join(' · ');
	}

	function actionOf(sheet: number, row: number): RowAction {
		if (moving[rowKey(sheet, row)]) return 'move';
		return decisionOf(wizard.sheets, wizard.boxes, sheet, row).action;
	}

	function pick(sheet: number, row: number, action: RowAction) {
		moving[rowKey(sheet, row)] = action === 'move';
		if (action !== 'move') wizard.decide(sheet, row, { action });
	}

	function moveTo(sheet: number, row: number, description: string) {
		if (!usableDescription(description)) return;
		moving[rowKey(sheet, row)] = false;
		wizard.decide(sheet, row, { action: 'move', description });
	}

	const sameAs = (group: DuplicateGroup) =>
		preview.products.filter(
			(p) =>
				p.brand_key === group.brandKey &&
				p.calibre_key === group.calibreKey &&
				p.name !== group.name
		);

	function split(product: ProductPreview, index: number, spelling: string) {
		const typed = apart[`${index}:${spelling}`] ?? '';
		if (!usableDescription(typed)) return;
		const rows = preview.sheets.flatMap((sheet) =>
			sheet.rows
				.filter((r) => r.product === index && r.values.description?.trim() === spelling)
				.map((r) => ({ sheet: sheet.sheet, row: r.row }))
		);
		delete apart[`${index}:${spelling}`];
		wizard.describe(rows, typed);
	}
</script>

{#if wizard.groups.length > 0}
	<section aria-labelledby="duplicates">
		<h3 id="duplicates">{m.imp_dup_title()}</h3>
		<p class="imp-muted">{m.imp_dup_intro()}</p>
		<p class={open > 0 ? 'imp-warn' : 'imp-ok'} role="status">
			{open > 0 ? m.imp_dup_open({ count: formatCount(open) }) : m.imp_dup_done()}
		</p>
		<ul class="imp-cards">
			{#each wizard.groups as group (group.id)}
				<li>
					<h3>
						#{group.boxNo}: {group.brand}
						{group.name} ({group.calibre})
					</h3>
					<p class={stillDuplicate(group, preview) ? 'imp-error' : 'imp-ok'}>
						{stillDuplicate(group, preview) ? m.imp_dup_unresolved() : m.imp_dup_resolved()}
					</p>
					{#if group.givenBefore}<p class="imp-muted">{m.imp_dup_given()}</p>{/if}
					{#each group.rows as at (rowKey(at.sheet, at.row))}
						{const row = $derived(rowOf(at.sheet, at.row))}
						{const action = $derived(actionOf(at.sheet, at.row))}
						<div class="row">
							<Select
								label={m.imp_dup_row({ row: at.row })}
								value={action}
								options={[
									{ value: 'keep', label: m.imp_dup_keep({ number: group.boxNo }) },
									{ value: 'renumber', label: m.imp_dup_renumber() },
									{ value: 'move', label: m.imp_dup_move() },
									{ value: 'exclude', label: m.imp_dup_exclude() }
								]}
								onchange={(next) => pick(at.sheet, at.row, next as RowAction)}
							/>
							<p class="imp-muted">
								{details(row)}
								{#if action === 'renumber' && row?.box_no != null}
									· {m.imp_gets_number({ number: row.box_no })}
								{/if}
							</p>
							{#if action === 'move'}
								<TextField
									label={m.imp_dup_other({ row: at.row })}
									value={decisionOf(wizard.sheets, wizard.boxes, at.sheet, at.row).description ??
										''}
									maxlength={100}
									autocomplete="off"
									list="other-{group.boxNo}-{at.row}"
									hint={m.imp_dup_other_hint()}
									onchange={(event) => moveTo(at.sheet, at.row, event.currentTarget.value)}
								/>
								<datalist id="other-{group.boxNo}-{at.row}">
									{#each sameAs(group) as product (product.name)}
										<option value={product.name}></option>
									{/each}
								</datalist>
							{/if}
						</div>
					{/each}
				</li>
			{/each}
		</ul>
	</section>
{/if}

<section aria-labelledby="products">
	<h3 id="products">{m.imp_products_title()}</h3>
	<p class="imp-muted">{m.imp_products_intro()}</p>
	<ul class="imp-cards">
		{#each preview.products as product, index (index)}
			<li>
				<h3>{product.brand} {product.name} ({product.calibre})</h3>
				<p class="imp-muted">
					{product.action === 'create' ? m.imp_product_new() : m.imp_product_existing()}
					· {m.imp_product_boxes({ boxes: formatCount(product.boxes) })}
					· {m.imp_product_numbers({
						kept: formatCount(product.kept_numbers),
						new: formatCount(product.new_numbers),
						next: product.next_box_no
					})}
				</p>
				{#each product.spellings as spelling (spelling)}
					<div class="row">
						<TextField
							label={m.imp_apart({ name: spelling })}
							maxlength={100}
							autocomplete="off"
							bind:value={
								() => apart[`${index}:${spelling}`] ?? '',
								(typed) => (apart[`${index}:${spelling}`] = typed)
							}
							hint={m.imp_apart_hint()}
						/>
						<Button
							variant="tinted"
							onclick={() => split(product, index, spelling)}
							disabled={!usableDescription(apart[`${index}:${spelling}`] ?? '')}
						>
							{m.imp_apart_button()}
						</Button>
					</div>
				{/each}
			</li>
		{/each}
	</ul>
	{#if moved.length > 0}
		<ul class="imp-cards">
			{#each moved as box (rowKey(box.sheet, box.row))}
				<li>
					<p>{m.imp_moved({ row: box.row, name: box.description ?? '' })}</p>
					<Button
						variant="plain"
						onclick={() => wizard.decide(box.sheet, box.row, { action: 'keep' })}
					>
						{m.imp_moved_back({ row: box.row })}
					</Button>
				</li>
			{/each}
		</ul>
	{/if}
</section>

<div class="imp-actions">
	<Button onclick={onnext} disabled={wizard.busy || wizard.stale}>{m.action_continue()}</Button>
	<Button variant="tinted" onclick={() => (wizard.step = 'lists')}>{m.imp_previous()}</Button>
	<Button variant="plain" onclick={() => wizard.cancel()}>{m.imp_cancel()}</Button>
</div>

<style>
	section,
	.row {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
</style>
