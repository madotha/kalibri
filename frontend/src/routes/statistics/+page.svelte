<script lang="ts">
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { api, type AmmoType, type Lists, type Statistics } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import '#lib/ammo/ammo.css';
	import { failureHere } from '#lib/ammo/fail.ts';
	import { calibreName, productName } from '#lib/ammo/view.ts';
	import { discreet } from '#lib/discreet.svelte.ts';
	import {
		dayOf,
		formatAmount,
		formatCount,
		formatDate,
		formatMoney,
		formatMonthShort,
		formatPerRound,
		formatYearMonth
	} from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { placeName } from '#lib/sessions/view.ts';
	import BarChart, { type Bar } from '#lib/statistics/BarChart.svelte';
	import { niceMax, peak } from '#lib/statistics/chart.ts';
	import PriceChart from '#lib/statistics/PriceChart.svelte';
	import { isShort, reachText } from '#lib/statistics/view.ts';
	import { Button, DiscreetSwitch } from '#lib/ui/index.ts';

	/**
	 * Statistik (M4.1, R-12, B-13, concept/data-model.md 7.6): cost per month, per session and per shot, shots per
	 * calibre and month for a year or the last 12 months; the price per round of every purchase of a product; how long
	 * the stock of each calibre lasts at the pace of the last 12 months. The numbers come from one answer
	 * (`GET /statistics`, never cached); the charts are drawn here, each with its values as a table. Discreet mode hides
	 * all of it. Pulling down loads it again, for the period and product chosen.
	 */
	let stats = $state<Statistics | null>(null);
	let lists = $state<Lists | null>(null);
	let types = $state<AmmoType[]>([]);
	let message = $state('');
	/** `''`: the last 12 months; else a year. */
	let period = $state('');
	/** The product whose prices are shown; the last one bought when none is chosen. */
	let chosen = $state('');
	let allSessions = $state(false);
	/** Sessions listed until the rest is asked for. */
	const FIRST = 10;

	let asked = 0;
	async function load() {
		const mine = ++asked;
		const today = dayOf(new Date().toISOString());
		try {
			const [s, l, t] = await Promise.all([
				api.statistics(period ? { year: Number(period), today } : { today }),
				api.lists(),
				api.ammoTypes()
			]);
			if (mine !== asked) return;
			[stats, lists, types] = [s, l, t];
			message = '';
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure && mine === asked) message = failureMessage(failure);
		}
	}

	onMount(() => void load());
	onPullRefresh(load);

	function choosePeriod() {
		allSessions = false;
		void load();
	}

	/** The years with sessions, and the one chosen (it stays even when its sessions went). */
	const years = $derived(
		[...(stats?.years ?? []), ...(period ? [Number(period)] : [])]
			.filter((year, index, all) => all.indexOf(year) === index)
			.sort((a, b) => b - a)
	);

	const monthBar = (month: { year: number; month: number }) => ({
		key: `${month.year}-${month.month}`,
		label: formatMonthShort(month.month),
		narrowLabel: formatMonthShort(month.month, true),
		name: formatYearMonth(month.year, month.month)
	});

	const costBars = $derived<Bar[]>(
		(stats?.months ?? []).map((month) => ({
			...monthBar(month),
			value: month.cost_rappen,
			text: month.cost_incomplete
				? m.home_cost_partial({ cost: formatMoney(month.cost_rappen) })
				: formatMoney(month.cost_rappen)
		}))
	);

	/** "… am meisten im März 2026: CHF 16.00", or only the total. */
	function peakOf(bars: Bar[]): string {
		const at = peak(bars.map((bar) => bar.value));
		return at < 0 ? '' : m.stats_peak({ month: bars[at].name, value: bars[at].text });
	}

	const costSummary = $derived(
		stats
			? [m.stats_cost_summary({ total: formatMoney(stats.totals.cost_rappen) }), peakOf(costBars)]
					.filter(Boolean)
					.join(' ')
			: ''
	);

	const calibreCharts = $derived.by(() => {
		if (!stats) return [];
		const months = stats.months;
		const top = niceMax(Math.max(0, ...stats.calibres.flatMap((c) => c.months)));
		return stats.calibres.map((calibre) => {
			const name = calibre.calibre_id
				? calibreName(lists, calibre.calibre_id)
				: m.stats_calibre_unknown();
			const bars: Bar[] = months.map((month, index) => ({
				...monthBar(month),
				value: calibre.months[index] ?? 0,
				text: formatCount(calibre.months[index] ?? 0)
			}));
			return {
				key: calibre.calibre_id ?? 'unknown',
				title: m.stats_calibre_title({ calibre: name, shots: formatCount(calibre.shots) }),
				summary: [
					m.stats_shots_summary({ calibre: name, shots: formatCount(calibre.shots) }),
					peakOf(bars)
				]
					.filter(Boolean)
					.join(' '),
				bars,
				top
			};
		});
	});

	const priced = $derived(
		(stats?.prices ?? [])
			.map((product) => {
				const type = types.find((t) => t.id === product.ammo_type_id);
				const calibre = type ? calibreName(lists, type.calibre_id) : '';
				return {
					...product,
					name: type
						? [productName(type, lists), calibre].filter(Boolean).join(' · ')
						: m.stats_product_unknown()
				};
			})
			.sort((a, b) => a.name.localeCompare(b.name))
	);
	/** The product of the latest purchase. */
	const latest = $derived(
		[...priced].sort((a, b) =>
			(b.points.at(-1)?.date ?? '').localeCompare(a.points.at(-1)?.date ?? '')
		)[0]?.ammo_type_id ?? ''
	);
	const product = $derived(
		priced.find((p) => p.ammo_type_id === chosen) ?? priced.find((p) => p.ammo_type_id === latest)
	);

	const sessions = $derived(
		allSessions ? (stats?.sessions ?? []) : (stats?.sessions ?? []).slice(0, FIRST)
	);
	type SessionStats = Statistics['sessions'][number];
	function costOf(session: SessionStats): string {
		const parts: string[] = [m.home_shots({ shots: formatCount(session.shots) })];
		if (session.defective > 0)
			parts.push(m.ses_defective_count({ count: formatCount(session.defective) }));
		if (session.cost_rappen != null) {
			const cost = formatMoney(session.cost_rappen);
			parts.push(session.cost_incomplete ? m.home_cost_partial({ cost }) : cost);
		} else if (session.cost_incomplete) parts.push(m.home_cost_incomplete());
		if (session.cost_per_shot_millis != null)
			parts.push(m.stats_per_shot({ price: formatPerRound(session.cost_per_shot_millis) }));
		return parts.join(' · ');
	}
</script>

<main class="page ammo stats">
	<div class="top">
		<a href={resolve('/')}>{m.action_back()}</a>
		<DiscreetSwitch />
	</div>
	<h1 class="page-title">{m.stats_title()}</h1>
	{#if message}<p class="message" role="alert">{message}</p>{/if}

	<label class="period">
		<span>{m.stats_period()}</span>
		<select bind:value={period} onchange={choosePeriod}>
			<option value="">{m.stats_period_last()}</option>
			{#each years as year (year)}
				<option value={String(year)}>{year}</option>
			{/each}
		</select>
	</label>

	{#if discreet.on}
		<p class="muted">{m.stats_hidden()}</p>
	{:else if stats}
		<p class="muted">
			{m.stats_period_range({
				from: formatDate(stats.period.from),
				until: formatDate(stats.period.until)
			})}
		</p>
		<div class="sections">
			<section class="card" aria-labelledby="cost-title">
				<h2 id="cost-title">{m.stats_cost_title()}</h2>
				<dl>
					<dt>{m.stats_sessions()}</dt>
					<dd>{formatCount(stats.totals.sessions)}</dd>
					<dt>{m.stats_shots()}</dt>
					<dd>{formatCount(stats.totals.shots)}</dd>
					<dt>{m.stats_stock_shots()}</dt>
					<dd>{formatCount(stats.totals.stock_shots)}</dd>
					{#if stats.totals.defective > 0}
						<dt>{m.stats_defective()}</dt>
						<dd>{formatCount(stats.totals.defective)}</dd>
					{/if}
					<dt>{m.stats_cost()}</dt>
					<dd class="total">
						{stats.totals.cost_incomplete
							? m.home_cost_partial({ cost: formatMoney(stats.totals.cost_rappen) })
							: formatMoney(stats.totals.cost_rappen)}
					</dd>
					<dt>{m.stats_cost_per_shot()}</dt>
					<dd class="total">
						{stats.totals.cost_per_shot_millis == null
							? '–'
							: formatPerRound(stats.totals.cost_per_shot_millis)}
					</dd>
				</dl>
				<p class="hint">{m.stats_cost_rule()}</p>
				<BarChart
					title={m.stats_cost_chart()}
					summary={costSummary}
					bars={costBars}
					tick={formatAmount}
					nameHeader={m.stats_month()}
					valueHeader={m.stats_cost()}
				/>
				<h3 id="sessions-title">{m.stats_sessions_title()}</h3>
				{#if stats.sessions.length === 0}
					<p class="muted">{m.stats_sessions_none()}</p>
				{:else}
					<ul class="rows" aria-labelledby="sessions-title">
						{#each sessions as session (session.id)}
							<li>
								<a class="row" href={resolve('/sessions/[id]', { id: session.id })}>
									<span class="main">
										{[formatDate(session.date), placeName(lists, session)]
											.filter(Boolean)
											.join(' · ')}
									</span>
									<span class="muted">{costOf(session)}</span>
								</a>
							</li>
						{/each}
					</ul>
					{#if !allSessions && stats.sessions.length > FIRST}
						<Button variant="tinted" onclick={() => (allSessions = true)}>
							{m.stats_sessions_all({ count: formatCount(stats.sessions.length) })}
						</Button>
					{/if}
				{/if}
			</section>

			<section class="card" aria-labelledby="shots-title">
				<h2 id="shots-title">{m.stats_shots_title()}</h2>
				{#if calibreCharts.length === 0}
					<p class="muted">{m.stats_shots_none()}</p>
				{:else}
					{#each calibreCharts as chart (chart.key)}
						<BarChart
							title={chart.title}
							summary={chart.summary}
							bars={chart.bars}
							top={chart.top}
							tick={formatCount}
							plot={70}
							nameHeader={m.stats_month()}
							valueHeader={m.stats_shots()}
						/>
					{/each}
				{/if}
			</section>

			<section class="card" aria-labelledby="prices-title">
				<h2 id="prices-title">{m.stats_prices_title()}</h2>
				{#if priced.length === 0 || !product}
					<p class="muted">{m.stats_prices_none()}</p>
				{:else}
					<label class="period">
						<span>{m.stats_product()}</span>
						<select
							value={product.ammo_type_id}
							onchange={(event) => (chosen = event.currentTarget.value)}
						>
							{#each priced as option (option.ammo_type_id)}
								<option value={option.ammo_type_id}>{option.name}</option>
							{/each}
						</select>
					</label>
					<PriceChart title={product.name} points={product.points} />
				{/if}
				<p class="hint">{m.stats_prices_rule()}</p>
			</section>

			<section class="card" aria-labelledby="reach-title">
				<h2 id="reach-title">{m.stats_reach_title()}</h2>
				<p class="hint">
					{m.stats_reach_rule({
						from: formatDate(stats.reach.from),
						until: formatDate(stats.reach.until)
					})}
				</p>
				{#if stats.reach.calibres.length === 0}
					<p class="muted">{m.home_stock_none()}</p>
				{:else}
					<ul class="rows reach">
						{#each stats.reach.calibres as calibre (calibre.calibre_id)}
							<li class="row">
								<span class="main">{calibreName(lists, calibre.calibre_id)}</span>
								<span class="muted">
									{m.stats_reach_numbers({
										rounds: formatCount(calibre.rounds),
										pace: formatCount(calibre.per_month)
									})}
								</span>
								<span class={['badge', { low: isShort(calibre) }]}>{reachText(calibre)}</span>
							</li>
						{/each}
					</ul>
				{/if}
			</section>
		</div>
	{:else if !message}
		<p role="status">{m.setup_loading()}</p>
	{/if}
</main>

<style>
	.period {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		margin-bottom: var(--space-3);
	}
	.period span {
		font-weight: 600;
	}
	select {
		min-height: var(--tap);
		max-width: 100%;
		padding: 0 var(--space-3);
		border: 1px solid var(--field-border);
		border-radius: var(--radius-control);
		background: var(--surface);
		color: var(--text);
		font: inherit;
		font-size: var(--input-size);
	}
	.sections {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		margin-top: var(--space-3);
	}
	.sections section {
		margin-bottom: 0;
	}
	dl {
		grid-template-columns: minmax(0, 1fr) auto;
	}
	dd {
		margin: 0;
		text-align: right;
		font-variant-numeric: tabular-nums;
	}
	.total {
		font-weight: 600;
	}
	.rows {
		padding: 0;
	}
	.reach .row {
		padding: var(--space-2) 0;
	}
	.message {
		color: var(--danger);
	}
	/* The desktop: two columns of cards, the charts wider. */
	@media (min-width: 64rem) {
		main.stats {
			max-width: calc(64rem + 2 * var(--space-4));
		}
		.sections {
			display: grid;
			grid-template-columns: repeat(2, minmax(0, 1fr));
			align-items: start;
		}
	}
</style>
