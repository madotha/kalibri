<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, failureOf, redirectFor, type ImportBatch } from '#lib/api/client.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { dayOf, formatDate } from '#lib/number.ts';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import Created from './Created.svelte';
	import { importMessage } from './messages.ts';
	import Undo from './Undo.svelte';

	/** The imports so far, newest first, each to be undone. */
	let batches = $state<ImportBatch[] | null>(null);
	let message = $state('');
	let undone = $state('');

	async function load() {
		try {
			batches = await api.importBatches();
			message = '';
		} catch (caught) {
			const failure = failureOf(caught);
			const to = redirectFor(failure);
			if (to) await goto(resolve(to), { invalidateAll: true });
			else message = importMessage(failure);
		}
	}

	onMount(load);
	onPullRefresh(load);
</script>

<section class="imp-step" aria-labelledby="batches">
	<h2 id="batches">{m.imp_batches_title()}</h2>
	{#if message}<p class="imp-error" role="alert">{message}</p>{/if}
	{#if undone}<p class="imp-ok" role="status">{undone}</p>{/if}
	{#if batches && batches.length === 0}<p class="imp-muted">{m.imp_batches_none()}</p>{/if}
	<ul class="imp-cards">
		{#each batches ?? [] as batch (batch.id)}
			<li>
				<h3>{batch.file_name}</h3>
				<p class="imp-muted">{formatDate(dayOf(batch.created_at))}</p>
				<Created {batch} />
				{#if batch.undone_at}
					<p class="imp-muted">{m.imp_undone_on({ date: formatDate(dayOf(batch.undone_at)) })}</p>
				{:else}
					<Undo
						{batch}
						onundone={async (done) => {
							undone = m.imp_undone({ name: done.file_name });
							await load();
						}}
					/>
				{/if}
			</li>
		{/each}
	</ul>
</section>
