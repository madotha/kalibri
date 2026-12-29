<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import { resolve } from '$app/paths';
	import { api, fieldErrors, type AmmoBox, type TakenNumber } from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { FormDraft } from '#lib/draft.svelte.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button, NumberInput } from '#lib/ui/index.ts';
	import { failureHere } from './fail.ts';
	import TakenNumbers from './TakenNumbers.svelte';
	import { countOf, remainingOf } from './view.ts';

	interface Props {
		box: AmmoBox;
		userId: string;
		/** Saved: load the purchase again. */
		ondone: () => Promise<void>;
		oncancel: () => void;
	}

	let { box, userId, ondone, oncancel }: Props = $props();

	/**
	 * The result screen, step 7 (concept/flows.md 2): another number for a box, or rounds that were used before (an
	 * `opening` movement).
	 */
	const draft = new FormDraft(
		untrack(() => userId),
		untrack(() => `ammo.fix.${box.id}`),
		untrack(() => ({ version: String(box.version), box_no: String(box.box_no), used: '' })),
		(stored, initial) => stored.version === initial.version
	);
	const values = $derived(draft.values);

	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});
	let taken = $state<TakenNumber[]>([]);
	let form = $state<HTMLFormElement>();
	onMount(() => form?.querySelector('input')?.focus());

	const error = (field: string) => (errors[field] ? fieldMessage(field, errors[field]) : undefined);

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		const number = countOf(values.box_no, 1, 999_999);
		const used = values.used.trim() === '' ? 0 : countOf(values.used);
		errors = {};
		taken = [];
		message = '';
		if (number === null) errors.box_no = 'invalid';
		if (used === null) errors.used = 'invalid';
		else if (used > box.rounds_remaining) errors.used = 'out_of_box';
		if (number === null || used === null || Object.keys(errors).length > 0) return;
		busy = true;
		try {
			if (number !== box.box_no) {
				await api.updateAmmoBox(box.id, {
					box_no: number,
					rounds_initial: box.rounds_initial,
					price_rappen: box.price_rappen,
					lot_no: box.lot_no,
					article_no: box.article_no,
					url: box.url,
					note: box.note,
					version: box.version
				});
			}
			if (used > 0) await api.bookMovement(box.id, { reason: 'opening', rounds: -used });
			draft.saved();
			await ondone();
		} catch (caught) {
			const failure = await failureHere(caught);
			if (!failure) return;
			const rejected = fieldErrors(failure);
			errors = rejected.rounds ? { used: rejected.rounds } : rejected;
			if (failure.kind === 'problem' && failure.code === 'box_number_taken') {
				taken = failure.taken ?? [];
			} else message = failureMessage(failure);
		} finally {
			busy = false;
		}
	}
</script>

<form class="card" bind:this={form} onsubmit={submit} novalidate>
	<h3>{m.ammo_box_named({ number: `#${box.box_no}` })}</h3>
	<p class="muted">{remainingOf(box)}</p>
	<NumberInput
		label={m.ammo_f_box_no()}
		mode="numeric"
		decimals={0}
		bind:value={values.box_no}
		error={error('box_no')}
	/>
	<NumberInput
		label={m.ammo_f_used_before()}
		mode="numeric"
		decimals={0}
		unit={m.lists_rounds_unit()}
		bind:value={values.used}
		error={error('used')}
	/>
	{#if taken.length > 0}<TakenNumbers {taken} lead={m.ammo_number_taken()} />{/if}
	{#if message}<p class="error" role="alert">{message}</p>{/if}
	<div class="actions">
		<Button type="submit" disabled={busy}>{m.items_save()}</Button>
		<Button
			variant="plain"
			onclick={() => {
				draft.discard();
				oncancel();
			}}
		>
			{m.action_cancel()}
		</Button>
		<a class="link" href={resolve('/ammo/boxes/[id]', { id: box.id })}>{m.ammo_box_open()}</a>
	</div>
</form>
