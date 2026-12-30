<script lang="ts">
	import type { StockBox } from '#lib/calc/allocation.ts';
	import { formatCount, formatDate } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { NumberInput } from '#lib/ui/index.ts';
	import { chosenOf, olderThan, type LineValues } from './form.ts';

	interface Props {
		line: LineValues;
		/** The boxes as this session sees them. */
		stock: StockBox[];
		/** The boxes of the line's product with rounds. */
		boxes: StockBox[];
		/** What the line takes out of the stock; null while that is no number. */
		rounds: number | null;
		error?: string;
		onchosen: (chosen: Record<string, string>) => void;
	}

	let { line, stock, boxes, rounds, error, onchosen }: Props = $props();

	/** "Schachteln wählen": the rounds per box, and whether they add up to the line. */
	const choice = $derived(chosenOf(line));
	const choosing = $derived(choice.chosen.length > 0 || choice.sum === null);
	/** Per chosen box: the number of an older one that was not chosen. */
	const older = $derived(
		new Map(
			boxes.flatMap((box) => {
				const number = olderThan(stock, line, box.id);
				return number === null ? [] : [[box.id, number] as const];
			})
		)
	);
</script>

<p class="muted">{m.ses_choose_auto()}</p>
<div class="boxes">
	{#each boxes as box (box.id)}
		<div>
			<NumberInput
				label={m.ses_choose_box({ number: `#${box.boxNo}` })}
				mode="numeric"
				decimals={0}
				hint={m.ses_choose_box_info({
					left: formatCount(box.available),
					date: formatDate(box.purchased)
				})}
				bind:value={
					() => line.chosen[box.id] ?? '', (value) => onchosen({ ...line.chosen, [box.id]: value })
				}
			/>
			{#if older.has(box.id)}
				<p class="warning" role="status">{m.ses_older({ number: `#${older.get(box.id)}` })}</p>
			{/if}
		</div>
	{/each}
</div>
{#if choosing && rounds !== null}
	<p class={{ muted: choice.sum === rounds, error: choice.sum !== rounds }} role="status">
		{m.ses_choose_sum({ chosen: formatCount(choice.sum ?? 0), total: formatCount(rounds) })}
	</p>
{/if}
{#if error}<p class="error">{error}</p>{/if}

<style>
	p {
		margin: 0;
	}
	.boxes {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	/* Side by side where there is room: a row of the desktop's table. */
	@media (min-width: 64rem) {
		.boxes {
			flex-direction: row;
			flex-wrap: wrap;
		}
		.boxes > div {
			flex: 0 1 14rem;
		}
	}
</style>
