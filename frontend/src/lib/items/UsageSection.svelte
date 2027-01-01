<script lang="ts">
	import { resolve } from '$app/paths';
	import type { ItemUsage, Lists } from '#lib/api/client.ts';
	import { discreet, HIDDEN } from '#lib/discreet.svelte.ts';
	import { formatCount, formatDate, formatMonth } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { placeName } from '#lib/sessions/view.ts';
	import { Button } from '#lib/ui/index.ts';

	/**
	 * "Verwendung" of a weapon (concept/flows.md 5.4): the round count, when it was last used, the shots per year and
	 * month and its sessions, newest first. With an unknown history the count is what was recorded, and what is known
	 * from before stands apart (concept/data-model.md 3). For an accessory the count and the sessions are those of the
	 * weapons it was on, from its first assignment.
	 */
	let {
		usage,
		lists,
		accessory = false
	}: { usage: ItemUsage; lists: Lists; accessory?: boolean } = $props();

	/** The day of the first assignment; the periods come newest first. */
	const since = $derived(accessory ? usage.periods.at(-1)?.mounted_on : undefined);

	/** Sessions shown until the rest is asked for. */
	const FIRST = 10;
	let all = $state(false);
	const sessions = $derived(all ? usage.sessions : usage.sessions.slice(0, FIRST));

	const count = (value: number) => (discreet.on ? HIDDEN : formatCount(value));
	const shots = (value: number, approximate: boolean) => {
		const text = count(value);
		return approximate && !discreet.on ? m.ses_approximately({ count: text }) : text;
	};
</script>

<section class="card" aria-labelledby="usage">
	<h2 id="usage">{m.items_usage_title()}</h2>

	<p class="total">
		{usage.history_unknown
			? m.items_usage_since({ count: shots(usage.shots_recorded, usage.approximate) })
			: m.items_usage_total({ count: shots(usage.round_count, usage.approximate) })}
	</p>
	{#if usage.round_count_start > 0}
		<p class="note">
			{usage.history_unknown
				? m.items_usage_known_before({ count: count(usage.round_count_start) })
				: m.items_usage_of_which_before({ count: count(usage.round_count_start) })}
		</p>
	{/if}
	{#if accessory}
		<p class="note">
			{since
				? m.items_usage_accessory_since({ date: formatDate(since) })
				: m.items_usage_accessory_never_assigned()}
		</p>
	{/if}
	<p>
		{usage.last_used
			? m.items_usage_last({ date: formatDate(usage.last_used) })
			: m.items_usage_never()}
	</p>

	{#if usage.years.length > 0}
		<table>
			<caption>{m.items_usage_periods()}</caption>
			<thead>
				<tr>
					<th scope="col">{m.items_usage_period()}</th>
					<th scope="col" class="number">{m.items_usage_shots()}</th>
				</tr>
			</thead>
			{#each usage.years as year (year.year)}
				<tbody>
					<tr class="year">
						<th scope="row">{year.year}</th>
						<td class="number">{shots(year.shots, year.approximate)}</td>
					</tr>
					{#each year.months as month (month.month)}
						<tr class="month">
							<th scope="row">{formatMonth(month.month)}</th>
							<td class="number">{shots(month.shots, month.approximate)}</td>
						</tr>
					{/each}
				</tbody>
			{/each}
		</table>

		<h3 id="usage-sessions">
			{accessory ? m.items_usage_sessions_accessory() : m.items_usage_sessions()}
		</h3>
		<ul aria-labelledby="usage-sessions">
			{#each sessions as session (session.session_id)}
				<li>
					<a href={resolve('/sessions/[id]', { id: session.session_id })}>
						<span class="when">
							{[formatDate(session.date), placeName(lists, session)].filter(Boolean).join(' · ')}
						</span>
						<span class="number">
							{m.items_usage_count({ count: shots(session.shots, session.approximate) })}
						</span>
					</a>
				</li>
			{/each}
		</ul>
		{#if !all && usage.sessions.length > FIRST}
			<Button variant="tinted" onclick={() => (all = true)}>{m.items_usage_all()}</Button>
		{/if}
	{/if}
</section>

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		margin-bottom: var(--space-4);
	}
	h2,
	h3 {
		font-size: var(--text-body);
	}
	p {
		margin: 0;
	}
	.total {
		font-weight: 600;
		font-variant-numeric: tabular-nums;
	}
	.note {
		color: var(--muted);
		font-size: var(--text-footnote);
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-variant-numeric: tabular-nums;
	}
	caption {
		text-align: left;
		font-weight: 600;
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
	.number {
		text-align: right;
		white-space: nowrap;
	}
	.year {
		border-top: 1px solid var(--border);
	}
	.year th,
	.year td {
		font-weight: 600;
	}
	.month th {
		padding-left: var(--space-3);
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li + li {
		border-top: 1px solid var(--border);
	}
	a {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		min-height: var(--tap);
		color: var(--primary);
	}
	.when {
		min-width: 0;
		overflow-wrap: anywhere;
	}
</style>
