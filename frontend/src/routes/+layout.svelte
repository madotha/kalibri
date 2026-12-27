<script lang="ts">
	import '../app.css';
	import { tick } from 'svelte';
	import { invalidateAll } from '$app/navigation';
	import { navigating, page } from '$app/state';
	import { redirectFor } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import { pullsToRefresh } from '#lib/gate.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { getLocale } from '#lib/paraglide/runtime.js';
	import { isStandalone } from '#lib/pwa/display.ts';
	import { reloadParts } from '#lib/pwa/refresh.ts';
	import { lookForUpdate, startUpdateWatch } from '#lib/pwa/update.svelte.ts';
	import StepUpDialog from '#lib/StepUpDialog.svelte';
	import { Button, PullRefresh, UpdateNotice } from '#lib/ui/index.ts';

	let { data, children } = $props();

	// The server could not say who is signed in (no connection, busy): say so instead of guessing. The page stays, with
	// what it shows and what is typed.
	const problem = $derived(
		data.failure !== null && redirectFor(data.failure) === null
			? failureMessage(data.failure)
			: null
	);

	$effect(startUpdateWatch);

	/** Not where something is typed or open: what is pulled there is the form or the dialog. */
	const pullable = (under: Element) =>
		pullsToRefresh(page.url.pathname) &&
		navigating.to === null &&
		Object.keys(page.state).length === 0 &&
		document.querySelector('dialog[open]') === null &&
		under.closest('textarea, input:focus') === null;

	/** Pulled down: everything on the page is asked for again, in place, so nothing typed is lost. */
	async function pulled() {
		lookForUpdate();
		// The account first: what the parts load depends on it.
		await invalidateAll();
		await tick();
		await reloadParts();
	}

	/** Back in the foreground or online again after a load that got no answer. */
	function reconnect() {
		if (data.failure?.kind === 'network' && document.visibilityState === 'visible') void pulled();
	}

	$effect(() => {
		document.documentElement.lang = getLocale();
		document.title = m.app_name();
	});
</script>

<svelte:window ononline={reconnect} />
<svelte:document onvisibilitychange={reconnect} />

{#if problem}
	<div class="problem">
		<p role="alert">{problem}</p>
		<Button variant="tinted" onclick={pulled}>{m.action_retry()}</Button>
	</div>
{/if}
{@render children()}
<UpdateNotice />
<StepUpDialog />
<!-- A browser has its own. Over plain http:// at a private address too, where there is no service worker. -->
{#if data.me && isStandalone()}
	<PullRefresh enabled={pullable} refresh={pulled} busyLabel={m.refresh_busy()} />
{/if}

<style>
	.problem {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-2);
		max-width: var(--content-max);
		margin-inline: auto;
		padding: calc(var(--space-3) + var(--safe-top)) var(--space-4) var(--space-3);
		background: var(--warn-bg);
		color: var(--warn);
		text-align: center;
	}
</style>
