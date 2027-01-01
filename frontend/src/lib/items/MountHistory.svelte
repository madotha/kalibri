<script lang="ts">
	import { resolve } from '$app/paths';
	import type { Item, ItemUsage, Lists } from '#lib/api/client.ts';
	import { discreet, HIDDEN } from '#lib/discreet.svelte.ts';
	import { formatCount, formatDate } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { itemName } from './view.ts';

	interface Props {
		/** Newest first. */
		periods: ItemUsage['periods'];
		/** The other ends: a weapon's accessories, or the weapons of an accessory. */
		items: Item[];
		lists: Lists;
		/** The page's item is the accessory. */
		accessory: boolean;
	}

	let { periods, items, lists, accessory }: Props = $props();

	/** What was on what, when, with the shots in that time (concept/flows.md 5.3). */
	const name = (id: string) => {
		const found = items.find((i) => i.id === id);
		if (found) return itemName(found, lists, discreet.on);
		return accessory ? m.mount_weapon() : m.accessories_pick();
	};
	const shots = (value: number, approximate: boolean) => {
		if (discreet.on) return m.items_usage_count({ count: HIDDEN });
		const count = formatCount(value);
		return m.items_usage_count({
			count: approximate ? m.ses_approximately({ count }) : count
		});
	};
</script>

<section class="card" aria-labelledby="history">
	<h2 id="history">{m.mount_history_title()}</h2>
	<ul>
		{#each periods as period, index (index)}
			<li>
				<a href={resolve('/items/[id]', { id: period.item_id })}>{name(period.item_id)}</a>
				<p class="line">
					<span>
						{period.removed_on
							? m.mount_period({
									from: formatDate(period.mounted_on),
									to: formatDate(period.removed_on)
								})
							: m.mount_since({ date: formatDate(period.mounted_on) })}
					</span>
					<span class="number">{shots(period.shots, period.approximate)}</span>
				</p>
				{#if period.note}<p class="note">{period.note}</p>{/if}
			</li>
		{/each}
	</ul>
	<p class="note">{m.mount_history_rule()}</p>
</section>

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		margin-bottom: var(--space-4);
	}
	h2 {
		font-size: var(--text-body);
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		padding-bottom: var(--space-2);
		overflow-wrap: anywhere;
	}
	li + li {
		border-top: 1px solid var(--border);
	}
	a {
		display: flex;
		align-items: center;
		min-height: var(--tap);
		color: var(--primary);
		font-weight: 600;
	}
	p {
		margin: 0;
	}
	.line {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: var(--space-2);
		font-variant-numeric: tabular-nums;
	}
	.number {
		white-space: nowrap;
	}
	.note {
		color: var(--muted);
		font-size: var(--text-footnote);
	}
</style>
