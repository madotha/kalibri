<script lang="ts">
	import { formatCount } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';

	/**
	 * The mark of a calibre below its threshold (R-09, B-10): an icon and a word, never the colour alone
	 * (concept/architecture.md 8). `threshold`: named when the caller may show it (not in discreet mode).
	 */
	let { threshold }: { threshold?: number | null } = $props();
</script>

<span class="low">
	<svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">
		<path d="M12 3 2 20h20L12 3Zm0 6v5m0 3v.01" />
	</svg>
	{threshold == null ? m.ammo_low() : m.ammo_low_below({ rounds: formatCount(threshold) })}
</span>

<style>
	.low {
		display: inline-flex;
		align-items: center;
		gap: var(--space-1);
		padding: 0 var(--space-2);
		border-radius: var(--radius-control);
		background: var(--warn-bg);
		color: var(--warn);
		font-size: var(--text-footnote);
		font-weight: 600;
	}
	svg {
		width: 1em;
		height: 1em;
		fill: none;
		stroke: currentColor;
		stroke-width: 2;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
</style>
