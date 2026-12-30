<script lang="ts">
	import { formatCount } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button } from '#lib/ui/index.ts';
	import type { Fix } from './form.ts';

	interface Props {
		/** The first line that wants more than the stock holds; null: closed. */
		shortage: { number: number; product: string; wanted: number; unallocated: number } | null;
		onfix: (fix: Fix) => void;
		oncancel: () => void;
	}

	let { shortage, onfix, oncancel }: Props = $props();

	/** "Zu wenig Munition" (concept/flows.md 3.3): lower, keep the rest open, or take it as foreign ammunition. */
	let dialog = $state<HTMLDialogElement>();
	const rest = $derived(formatCount(shortage?.unallocated ?? 0));

	$effect(() => {
		if (!dialog) return;
		if (shortage && !dialog.open) dialog.showModal();
		if (!shortage && dialog.open) dialog.close();
	});
</script>

<dialog bind:this={dialog} aria-labelledby="shortage-title" {oncancel}>
	{#if shortage}
		<div class="stack">
			<h2 id="shortage-title">{m.ses_shortage_title()}</h2>
			<p>
				{m.ses_shortage_text({
					number: String(shortage.number),
					product: shortage.product,
					wanted: formatCount(shortage.wanted),
					there: formatCount(shortage.wanted - shortage.unallocated)
				})}
			</p>
			<Button variant="outline" onclick={() => onfix('lower')}>
				{m.ses_shortage_lower({ count: formatCount(shortage.wanted - shortage.unallocated) })}
			</Button>
			<Button variant="outline" onclick={() => onfix('keep')}>
				{m.ses_shortage_keep({ count: rest })}
			</Button>
			<Button variant="outline" onclick={() => onfix('foreign')}>
				{m.ses_shortage_foreign({ count: rest })}
			</Button>
			<Button variant="plain" onclick={oncancel}>{m.action_cancel()}</Button>
		</div>
	{/if}
</dialog>

<style>
	dialog {
		width: min(100% - 2 * var(--space-4), var(--content-max));
		padding: var(--space-5) var(--space-4);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--surface);
		color: var(--text);
		box-shadow: var(--shadow);
	}
	.stack {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	h2 {
		font-size: var(--text-title);
	}
	p {
		margin: 0;
	}
</style>
