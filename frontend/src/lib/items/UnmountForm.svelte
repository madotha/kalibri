<script lang="ts">
	import { m } from '#lib/paraglide/messages.js';
	import { Button, TextField } from '#lib/ui/index.ts';
	import { today } from './view.ts';

	interface Props {
		/** What the question names. */
		name: string;
		busy: boolean;
		onremove: (on: string) => void;
		oncancel: () => void;
	}

	let { name, busy, onremove, oncancel }: Props = $props();

	/** "Entfernen": the end of an assignment, today unless another day is chosen. */
	let on = $state(today());

	function submit(event: SubmitEvent) {
		event.preventDefault();
		if (!busy && on) onremove(on);
	}
</script>

<form onsubmit={submit} novalidate>
	<p>{m.mount_remove_confirm({ name })}</p>
	<TextField
		label={m.mount_until()}
		type="date"
		bind:value={on}
		error={on ? undefined : m.field_required()}
		required
	/>
	<div class="actions">
		<Button type="submit" disabled={busy}>{m.mount_remove_submit()}</Button>
		<Button variant="plain" onclick={oncancel}>{m.action_cancel()}</Button>
	</div>
</form>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-3) 0;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
</style>
