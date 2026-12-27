<script lang="ts">
	import { m } from '#lib/paraglide/messages.js';
	import { applyUpdate, update } from '#lib/pwa/update.svelte.ts';
	import Button from './Button.svelte';
</script>

{#if update.waiting}
	<div class="update card" role="status">
		<span>{m.update_available()}</span>
		<Button onclick={applyUpdate}>{m.update_reload()}</Button>
	</div>
{/if}

<style>
	/* At the bottom of the window, and after the page's content: at the end of a long page it covers nothing. */
	.update {
		position: sticky;
		bottom: calc(var(--space-3) + var(--safe-bottom));
		display: flex;
		align-items: center;
		justify-content: space-between;
		flex-wrap: wrap;
		gap: var(--space-2) var(--space-4);
		width: min(100% - 2 * var(--space-4), var(--content-max));
		margin: 0 auto var(--space-3);
	}
</style>
