<script lang="ts">
	import type { CostSection, CostSplit } from '#lib/api/client.ts';
	import { lineTotal } from '#lib/calc/settlement.ts';
	import { discreet, HIDDEN } from '#lib/discreet.svelte.ts';
	import { formatMoney, millisOf, rappenOf } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { newId } from '#lib/sessions/form.ts';
	import { Button, NumberInput, TextField } from '#lib/ui/index.ts';
	import type { CostValues, Person } from './model.ts';
	import { personName } from './view.ts';

	interface Props {
		title: string;
		section: CostSection;
		/** All cost lines of the event, of both sections. */
		costs: CostValues[];
		people: Person[];
		error: (field: string) => string | undefined;
		onchange: (costs: CostValues[]) => void;
	}

	let { title, section, costs, people, error, onchange }: Props = $props();

	/** The rent and the other lines of one section, each split by shots, evenly or by typed amounts. */
	const LINES_MAX = 50;
	const set = (key: string, part: Partial<CostValues>) =>
		onchange(costs.map((c) => (c.key === key ? { ...c, ...part } : c)));

	function add() {
		onchange([
			...costs,
			{
				key: newId(),
				id: '',
				section,
				description: '',
				quantity: '1',
				price: '',
				split: 'by_shots',
				excluded: [],
				amounts: {}
			}
		]);
	}

	function total(line: CostValues): number | null {
		try {
			if (line.split === 'direct') {
				return people.reduce((sum, p) => sum + (rappenOf(line.amounts[p.key] ?? '') ?? 0), 0);
			}
			const quantity = millisOf(line.quantity);
			const price = rappenOf(line.price);
			return quantity === null || price === null ? null : lineTotal(quantity, price);
		} catch {
			return null;
		}
	}

	const id = $props.id();
</script>

<section aria-labelledby="{id}-title">
	<h2 id="{id}-title">{title}</h2>
	{#each costs as line, i (line.key)}
		{#if line.section === section}
			{const at = $derived((field: string) => error(`cost_lines[${i}].${field}`))}
			{const sum = $derived(total(line))}
			{const label = $derived(line.description || title)}
			<div class="entry" role="group" aria-label={label}>
				<div class="line">
					<TextField
						label={m.ev_description()}
						autocomplete="off"
						maxlength={200}
						error={at('description')}
						bind:value={() => line.description, (v) => set(line.key, { description: v })}
					/>
					{#if line.split !== 'direct'}
						<NumberInput
							label={m.ev_quantity()}
							decimals={3}
							error={at('quantity_milli')}
							bind:value={() => line.quantity, (v) => set(line.key, { quantity: v })}
						/>
						<NumberInput
							label={m.ev_rate()}
							decimals={2}
							error={at('unit_price_rappen')}
							bind:value={() => line.price, (v) => set(line.key, { price: v })}
						/>
					{/if}
					<div class="area">
						<label for="{id}-{line.key}-split">{m.ev_split()}</label>
						<select
							id="{id}-{line.key}-split"
							value={line.split}
							onchange={(e) => set(line.key, { split: e.currentTarget.value as CostSplit })}
						>
							<option value="by_shots">{m.ev_split_by_shots()}</option>
							<option value="equal">{m.ev_split_equal()}</option>
							<option value="direct">{m.ev_split_direct()}</option>
						</select>
					</div>
				</div>
				{#if line.split === 'equal'}
					<div class="actions" role="group" aria-label={m.ev_split_who()}>
						{#each people as person (person.key)}
							<label class="check">
								<input
									type="checkbox"
									checked={!line.excluded.includes(person.key)}
									onchange={(e) =>
										set(line.key, {
											excluded: e.currentTarget.checked
												? line.excluded.filter((k) => k !== person.key)
												: [...line.excluded, person.key]
										})}
								/>
								<span>{personName(person)}</span>
							</label>
						{/each}
					</div>
				{:else if line.split === 'direct'}
					<div class="line">
						{#each people as person, p (person.key)}
							<NumberInput
								label={m.ev_amount_of({ name: personName(person) })}
								decimals={2}
								error={at(`amounts[${p}]`)}
								bind:value={
									() => line.amounts[person.key] ?? '',
									(v) => set(line.key, { amounts: { ...line.amounts, [person.key]: v } })
								}
							/>
						{/each}
					</div>
				{/if}
				<div class="top-line">
					<span class="name">
						{sum === null || discreet.on
							? m.ev_line_total({ amount: discreet.on ? HIDDEN : '–' })
							: m.ev_line_total({ amount: formatMoney(sum) })}
					</span>
					<Button
						variant="plain"
						aria-label={m.ev_remove_line({ name: label })}
						onclick={() => onchange(costs.filter((c) => c.key !== line.key))}
					>
						{m.ev_remove()}
					</Button>
				</div>
			</div>
		{/if}
	{/each}
	{#if costs.length < LINES_MAX}
		<div class="actions">
			<Button variant="tinted" onclick={add} aria-label={m.ev_add_line_to({ section: title })}>
				{m.ev_add_line()}
			</Button>
		</div>
	{/if}
</section>
