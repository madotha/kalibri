<script lang="ts" module>
	export interface Bar {
		key: string;
		/** Under the column: "Jan." or, where it is narrow, "J". */
		label: string;
		narrowLabel: string;
		/** The row of the table: "Januar 2026". */
		name: string;
		value: number;
		/** The value as the table shows it. */
		text: string;
	}
</script>

<script lang="ts">
	import { m } from '#lib/paraglide/messages.js';
	import { along, column, gridLines, niceMax } from './chart.ts';

	/**
	 * A column per month, drawn by the app as SVG (concept/data-model.md 7.6). The chart is an image with a short
	 * description; the table under it, folded, has every value: the text alternative. `top` gives several charts one
	 * scale (shots per calibre).
	 */
	interface Props {
		title: string;
		/** What the chart shows, in one sentence, for a screen reader. */
		summary: string;
		bars: Bar[];
		/** The top of the scale; the smallest that holds the largest value if not named. */
		top?: number;
		/** A value of the scale, as its line is labelled. */
		tick: (value: number) => string;
		nameHeader: string;
		valueHeader: string;
		/** Height of the columns in pixels. */
		plot?: number;
		/** The heading level of the title. */
		level?: 'h2' | 'h3';
	}
	let {
		title,
		summary,
		bars,
		top,
		tick,
		nameHeader,
		valueHeader,
		plot = 110,
		level = 'h3'
	}: Props = $props();

	const id = $props.id();
	/** Room above the columns for the label of the top line, and below them for the months. */
	const ABOVE = 16;
	const BELOW = 20;
	/** Narrower slots get one letter per month. */
	const NARROW = 34;

	let width = $state(0);
	const scale = $derived(top ?? niceMax(Math.max(0, ...bars.map((bar) => bar.value))));
	const height = $derived(ABOVE + plot + BELOW);
	const slot = $derived(bars.length > 0 ? width / bars.length : 0);
	const columns = $derived(bars.map((_, index) => column(index, slot)));
	const y = (value: number) => ABOVE + plot - along(value, scale, plot);
</script>

<figure aria-labelledby="{id}-title">
	<svelte:element this={level} id="{id}-title" class="title">{title}</svelte:element>
	<div class="plot" bind:clientWidth={width}>
		{#if width > 0}
			<svg {width} {height} viewBox="0 0 {width} {height}" role="img" aria-label={summary}>
				{#each gridLines(scale) as line (line)}
					<line class="grid" x1="0" x2={width} y1={y(line)} y2={y(line)} />
					<text class="tick" x="0" y={y(line) - 3}>{tick(line)}</text>
				{/each}
				{#each bars as bar, index (bar.key)}
					<rect
						class="bar"
						x={columns[index].x}
						y={y(bar.value)}
						width={columns[index].width}
						height={ABOVE + plot - y(bar.value)}
					/>
					<text
						class="label"
						x={columns[index].x + columns[index].width / 2}
						y={height - 5}
						text-anchor="middle"
					>
						{slot < NARROW ? bar.narrowLabel : bar.label}
					</text>
				{/each}
				<line class="base" x1="0" x2={width} y1={ABOVE + plot} y2={ABOVE + plot} />
			</svg>
		{/if}
	</div>
	<details>
		<summary>{m.stats_as_table()}</summary>
		<table>
			<caption class="visually-hidden">{title}</caption>
			<thead>
				<tr>
					<th scope="col">{nameHeader}</th>
					<th scope="col" class="number">{valueHeader}</th>
				</tr>
			</thead>
			<tbody>
				{#each bars as bar (bar.key)}
					<tr>
						<th scope="row">{bar.name}</th>
						<td class="number">{bar.text}</td>
					</tr>
				{/each}
			</tbody>
		</table>
	</details>
</figure>

<style>
	figure {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		min-width: 0;
		margin: 0;
	}
	.title {
		margin: 0;
		font-size: var(--text-body);
	}
	.plot {
		width: 100%;
		min-width: 0;
	}
	svg {
		display: block;
		overflow: visible;
	}
	.bar {
		fill: var(--primary);
	}
	.grid {
		stroke: var(--border);
		stroke-width: 1;
	}
	.base {
		stroke: var(--field-border);
		stroke-width: 1;
	}
	.tick,
	.label {
		fill: var(--muted);
		font-size: 11px;
		font-variant-numeric: tabular-nums;
	}
	summary {
		display: flex;
		align-items: center;
		min-height: var(--tap);
		color: var(--primary);
		cursor: pointer;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-variant-numeric: tabular-nums;
	}
	th,
	td {
		padding: var(--space-1) 0;
		text-align: left;
		font-weight: 400;
	}
	thead th {
		color: var(--muted);
		font-size: var(--text-footnote);
	}
	tbody tr + tr {
		border-top: 1px solid var(--border);
	}
	.number {
		text-align: right;
		white-space: nowrap;
	}
</style>
