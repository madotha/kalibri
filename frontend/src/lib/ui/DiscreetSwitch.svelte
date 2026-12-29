<script lang="ts">
	import { discreet, setDiscreet } from '#lib/discreet.svelte.ts';
	import { m } from '#lib/paraglide/messages.js';

	/**
	 * The switch of discreet mode (concept/flows.md 8), in the header of every page that shows values. It stays on, on
	 * this device, until switched off.
	 */
</script>

<button
	type="button"
	class="switch"
	aria-pressed={discreet.on}
	onclick={() => setDiscreet(!discreet.on)}
>
	<svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true">
		<path
			d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12Z"
			fill="none"
			stroke="currentColor"
			stroke-width="2"
		/>
		<circle cx="12" cy="12" r="3" fill="none" stroke="currentColor" stroke-width="2" />
		{#if discreet.on}
			<path d="M4 20 20 4" stroke="currentColor" stroke-width="2" />
		{/if}
	</svg>
	<span>{m.discreet_mode()}</span>
</button>

<style>
	.switch {
		display: inline-flex;
		align-items: center;
		gap: var(--space-2);
		min-height: var(--tap);
		min-width: var(--tap);
		padding: 0 var(--space-3);
		border: 1px solid var(--field-border);
		border-radius: var(--radius-control);
		background: var(--surface);
		color: var(--text);
		font-weight: 600;
		cursor: pointer;
	}
	.switch[aria-pressed='true'] {
		border-color: var(--primary);
		background: var(--tint);
		color: var(--primary);
	}
</style>
