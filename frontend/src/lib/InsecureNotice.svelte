<script lang="ts">
	import { m } from '#lib/paraglide/messages.js';
	import { isSecure } from './secure-context.ts';

	interface Props {
		/** Whether the page is a secure context; the browser's answer unless a test says otherwise. */
		secure?: boolean;
	}

	/**
	 * Kalibri runs over plain http:// at a private address (PUBLIC_URL): whoever administers it is told what that
	 * means, on the administration and in the setup wizard. Nothing is shown over https:// or on localhost.
	 */
	let { secure = isSecure() }: Props = $props();
</script>

{#if !secure}<p class="insecure" role="note">{m.insecure_notice()}</p>{/if}

<style>
	.insecure {
		margin-block: var(--space-3);
		padding: var(--space-3);
		border-radius: var(--radius-control);
		background: var(--warn-bg);
		color: var(--warn);
	}
</style>
