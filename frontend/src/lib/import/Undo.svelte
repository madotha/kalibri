<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, failureOf, redirectFor, type ImportBatch } from '#lib/api/client.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { withStepUp } from '#lib/step-up.svelte.ts';
	import { Button } from '#lib/ui/index.ts';
	import { importMessage } from './messages.ts';

	/** "Import rückgängig machen" of one batch: asked once more, then the step-up. */
	let { batch, onundone }: { batch: ImportBatch; onundone: (batch: ImportBatch) => unknown } =
		$props();

	let asking = $state(false);
	let busy = $state(false);
	let message = $state('');

	async function undo() {
		busy = true;
		message = '';
		try {
			const undone = await withStepUp(() => api.undoImport(batch.id));
			asking = false;
			await onundone(undone);
		} catch (caught) {
			const failure = failureOf(caught);
			const to = redirectFor(failure);
			if (to) await goto(resolve(to), { invalidateAll: true });
			else if (failure.kind !== 'step_up_required') message = importMessage(failure);
			asking = false;
		} finally {
			busy = false;
		}
	}
</script>

{#if asking}
	<p>{m.imp_undo_confirm({ name: batch.file_name })}</p>
	<div class="imp-actions">
		<Button variant="danger" onclick={undo} disabled={busy}>{m.imp_undo_submit()}</Button>
		<Button variant="tinted" onclick={() => (asking = false)}>{m.action_cancel()}</Button>
	</div>
{:else}
	<div class="imp-actions">
		<Button
			variant="tinted"
			onclick={() => {
				message = '';
				asking = true;
			}}
		>
			{m.imp_undo()}
		</Button>
	</div>
{/if}
{#if message}<p class="imp-error" role="alert">{message}</p>{/if}
