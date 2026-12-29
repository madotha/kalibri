<script lang="ts">
	import { untrack } from 'svelte';
	import { FormDraft } from '#lib/draft.svelte.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button, Picker, TextField } from '#lib/ui/index.ts';
	import { today } from './view.ts';

	interface Props {
		/** The label of the picker: "Zubehör" on a weapon, "Waffe" on an accessory. */
		label: string;
		options: { id: string; label: string }[];
		userId: string;
		/** The draft's name. */
		form: string;
		busy: boolean;
		/** Saves; true when it did. */
		onsave: (picked: string, on: string, note: string) => Promise<boolean>;
		oncancel: () => void;
	}

	let { label, options, userId, form, busy, onsave, oncancel }: Props = $props();

	/** "Zubehör zuordnen" and "ändern" (concept/flows.md 5.3): what goes where, and from when. */
	const draft = new FormDraft(
		untrack(() => userId),
		untrack(() => form),
		{ picked: '', on: today(), note: '' }
	);
	const values = $derived(draft.values);
	let missing = $state(false);

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		// A draft may name something that is no longer free.
		missing = !options.some((o) => o.id === values.picked);
		if (missing || !values.on) return;
		if (await onsave(values.picked, values.on, values.note.trim())) draft.discard();
	}

	function cancel() {
		draft.discard();
		oncancel();
	}
</script>

<form onsubmit={submit} novalidate>
	<Picker
		{label}
		{options}
		selected={values.picked}
		onpick={(picked) => {
			values.picked = picked;
			missing = false;
		}}
		error={missing ? m.field_required() : undefined}
	/>
	<TextField
		label={m.mount_from()}
		type="date"
		bind:value={values.on}
		error={values.on ? undefined : m.field_required()}
		required
	/>
	<TextField
		label={m.items_optional({ label: m.mount_note() })}
		bind:value={values.note}
		autocomplete="off"
		maxlength={200}
	/>
	<div class="actions">
		<Button type="submit" disabled={busy}>{m.items_save()}</Button>
		<Button variant="plain" onclick={cancel}>{m.action_cancel()}</Button>
	</div>
</form>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
</style>
