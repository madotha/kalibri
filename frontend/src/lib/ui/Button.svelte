<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { HTMLButtonAttributes } from 'svelte/elements';

	interface Props extends HTMLButtonAttributes {
		/**
		 * `filled`: the main action; `outline`: a second choice of the same weight; `tinted`: everything next to the
		 * main action; `plain`: text only; `danger`: deletes something.
		 */
		variant?: 'filled' | 'outline' | 'tinted' | 'plain' | 'danger';
		/** `large`: the one main action of a card or form, over the full width. */
		size?: 'normal' | 'large';
		/** Renders a link that looks like the button. The caller passes a resolved address. */
		href?: string;
		children: Snippet;
	}

	let {
		variant = 'filled',
		size = 'normal',
		type = 'button',
		href,
		children,
		...rest
	}: Props = $props();
</script>

{#if href !== undefined}
	<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- the caller resolves it -->
	<a class={[variant, size]} {href}>{@render children()}</a>
{:else}
	<button class={[variant, size]} {type} {...rest}>{@render children()}</button>
{/if}

<style>
	button,
	a {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: var(--space-2);
		min-height: var(--tap);
		min-width: var(--tap);
		max-width: 100%;
		/* Long words with very large text break instead of leaving the window. */
		overflow-wrap: anywhere;
		padding: var(--space-2) var(--space-4);
		border: 1px solid transparent;
		border-radius: var(--radius-control);
		font-weight: 600;
		text-align: center;
		text-decoration: none;
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
	}
	.large {
		width: 100%;
		min-height: var(--button-large);
	}
	.filled {
		background: var(--primary);
		color: var(--on-primary);
	}
	.outline {
		border-color: var(--primary);
		background: transparent;
		color: var(--primary);
	}
	.tinted {
		background: var(--tint);
		color: var(--primary);
	}
	.plain {
		background: transparent;
		color: var(--primary);
	}
	.danger {
		border-color: var(--danger);
		background: var(--surface);
		color: var(--danger);
	}
	button:disabled {
		opacity: 0.45;
		cursor: not-allowed;
	}
</style>
