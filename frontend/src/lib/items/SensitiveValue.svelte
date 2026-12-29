<script lang="ts">
	import { onDestroy } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, redirectFor } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Reveal, type SensitiveField, type Shown } from './reveal.ts';

	interface Props {
		itemId: string;
		field: SensitiveField;
		/** What the value is, for the button's name ("Seriennummer anzeigen"). */
		label: string;
	}

	let { itemId, field, label }: Props = $props();

	/**
	 * A class A value, masked until tapped (concept/flows.md 1): the value is fetched for this tap, shown, and dropped
	 * after 30 seconds, on "Verbergen", when the page is left or the app goes into the background. It lives in this
	 * component only (src/lib/items/reveal.ts).
	 */
	let shown = $state<Shown>({ state: 'masked' });
	// svelte-ignore state_referenced_locally (one item per component: the caller keys it)
	const reveal = new Reveal(
		() => api.itemSensitive(itemId),
		field,
		(next) => {
			shown = next;
			if (next.state === 'failed') {
				const to = redirectFor(next.failure);
				if (to) void goto(resolve(to), { invalidateAll: true });
			}
		}
	);

	onDestroy(() => reveal.hide());

	function hidden() {
		if (document.visibilityState === 'hidden') reveal.hide();
	}

	const open = $derived(shown.state !== 'masked');
	const failure = $derived(
		shown.state !== 'failed'
			? ''
			: shown.failure.kind === 'retry' && shown.failure.status === 429
				? m.items_reveal_wait({ seconds: shown.failure.seconds ?? 30 })
				: failureMessage(shown.failure)
	);
</script>

<svelte:document onvisibilitychange={hidden} />
<svelte:window onpagehide={() => reveal.hide()} />

<span class="sensitive">
	<span class="value" aria-live="polite">
		{#if shown.state === 'readable'}
			<span class="readable">{shown.value}</span>
		{:else if shown.state === 'unreadable'}
			<span class="muted">{m.items_unreadable()}</span>
		{:else if shown.state === 'none'}
			<span class="muted">{m.items_none()}</span>
		{:else if shown.state === 'loading'}
			<span class="muted">{m.items_reveal_loading()}</span>
		{:else if shown.state === 'failed'}
			<span class="failed" role="alert">{failure}</span>
		{:else}
			<span aria-hidden="true">••••••</span>
			<span class="visually-hidden">{m.items_masked()}</span>
		{/if}
	</span>
	<!-- The name says what is shown; the visible word is part of it (WCAG 2.5.3). -->
	<button
		type="button"
		aria-label={open ? m.items_hide_value({ label }) : m.items_show_value({ label })}
		onclick={() => (open ? reveal.hide() : reveal.show())}
	>
		{open ? m.items_hide() : m.items_show()}
	</button>
</span>

<style>
	.sensitive {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-1) var(--space-2);
	}
	.value {
		min-width: 0;
		overflow-wrap: anywhere;
		font-variant-numeric: tabular-nums;
	}
	.readable {
		user-select: all;
	}
	.muted {
		color: var(--muted);
	}
	.failed {
		display: block;
		padding: var(--space-1) var(--space-2);
		border-radius: var(--radius-control);
		background: var(--warn-bg);
		color: var(--warn);
	}
	button {
		min-height: var(--tap);
		min-width: var(--tap);
		padding: 0 var(--space-2);
		border: 0;
		border-radius: var(--radius-control);
		background: transparent;
		color: var(--primary);
		font-weight: 600;
		cursor: pointer;
	}
</style>
