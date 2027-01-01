<script lang="ts">
	import type { PricePoint } from '#lib/api/client.ts';
	import { formatCount, formatDate, formatMillis, formatPerRound } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { along, dayNumber, gridLines, niceMax, timeAxis } from './chart.ts';

	/**
	 * The price per round of one product over time, one point per purchase (concept/data-model.md 7.6), drawn by the
	 * app as SVG: the points on a time axis, joined by a line. The folded table under it has every purchase: the text
	 * alternative.
	 */
	let { title, points }: { title: string; points: PricePoint[] } = $props();

	const id = $props.id();
	const ABOVE = 16;
	const PLOT = 120;
	const BELOW = 22;
	const HEIGHT = ABOVE + PLOT + BELOW;
	/** Room left and right of the first and last point. */
	const SIDE = 8;

	let width = $state(0);
	const scale = $derived(niceMax(Math.max(0, ...points.map((p) => p.per_round_millis))));
	const xs = $derived(
		timeAxis(
			points.map((p) => dayNumber(p.date)),
			Math.max(0, width - 2 * SIDE)
		).map((x) => x + SIDE)
	);
	const y = (value: number) => ABOVE + PLOT - along(value, scale, PLOT);
	const line = $derived(points.map((p, i) => `${xs[i]},${y(p.per_round_millis)}`).join(' '));
	const first = $derived(points[0]);
	const last = $derived(points[points.length - 1]);
	const summary = $derived(
		first && last
			? m.stats_price_summary({
					count: formatCount(points.length),
					first: formatPerRound(first.per_round_millis),
					firstDate: formatDate(first.date),
					last: formatPerRound(last.per_round_millis),
					lastDate: formatDate(last.date)
				})
			: title
	);
</script>

<figure aria-labelledby="{id}-title">
	<h3 id="{id}-title" class="title">{title}</h3>
	<div class="plot" bind:clientWidth={width}>
		{#if width > 0 && first && last}
			<svg {width} height={HEIGHT} viewBox="0 0 {width} {HEIGHT}" role="img" aria-label={summary}>
				{#each gridLines(scale) as value (value)}
					<line class="grid" x1="0" x2={width} y1={y(value)} y2={y(value)} />
					<text class="tick" x="0" y={y(value) - 3}>{formatMillis(value)}</text>
				{/each}
				<line class="base" x1="0" x2={width} y1={ABOVE + PLOT} y2={ABOVE + PLOT} />
				{#if points.length > 1}
					<polyline class="trend" points={line} />
				{/if}
				{#each points as point, index (point.purchase_id)}
					<circle class="point" cx={xs[index]} cy={y(point.per_round_millis)} r="4" />
				{/each}
				<text class="label" x="0" y={HEIGHT - 5}>{formatDate(first.date)}</text>
				{#if points.length > 1}
					<text class="label" x={width} y={HEIGHT - 5} text-anchor="end">
						{formatDate(last.date)}
					</text>
				{/if}
			</svg>
		{/if}
	</div>
	<details>
		<summary>{m.stats_as_table()}</summary>
		<table>
			<caption class="visually-hidden">{title}</caption>
			<thead>
				<tr>
					<th scope="col">{m.stats_price_bought()}</th>
					<th scope="col" class="number">{m.stats_price_rounds()}</th>
					<th scope="col" class="number">{m.stats_price_per_round()}</th>
				</tr>
			</thead>
			<tbody>
				{#each points as point (point.purchase_id)}
					<tr>
						<th scope="row">{formatDate(point.date)}</th>
						<td class="number">{formatCount(point.rounds)}</td>
						<td class="number">{formatPerRound(point.per_round_millis)}</td>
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
	.grid {
		stroke: var(--border);
		stroke-width: 1;
	}
	.base {
		stroke: var(--field-border);
		stroke-width: 1;
	}
	.trend {
		fill: none;
		stroke: var(--primary);
		stroke-width: 2;
		stroke-linejoin: round;
	}
	.point {
		fill: var(--surface);
		stroke: var(--primary);
		stroke-width: 2;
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
