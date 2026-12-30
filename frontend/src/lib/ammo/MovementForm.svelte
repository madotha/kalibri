<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import {
		api,
		fieldErrors,
		type AmmoBox,
		type BoxDetail,
		type MovementReason
	} from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { FormDraft } from '#lib/draft.svelte.ts';
	import { today } from '#lib/items/view.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button, ChoiceGroup, Stepper, TextField } from '#lib/ui/index.ts';
	import { failureHere } from './fail.ts';
	import { countOf, reasonLabel, remainingOf } from './view.ts';

	interface Props {
		box: AmmoBox;
		userId: string;
		ondone: (next: BoxDetail) => void;
		oncancel: () => void;
	}

	let { box, userId, ondone, oncancel }: Props = $props();

	/** "Abbuchen": rounds out of one box with a reason; only a correction may also put rounds back. */
	const draft = new FormDraft(
		untrack(() => userId),
		untrack(() => `ammo.box.${box.id}.book`),
		{ reason: '', direction: 'out', rounds: '', date: today(), note: '' }
	);
	const values = $derived(draft.values);
	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});
	let form = $state<HTMLFormElement>();
	onMount(() => form?.querySelector('input')?.focus());

	const error = (field: string) => (errors[field] ? fieldMessage(field, errors[field]) : undefined);
	const reasons = (['given', 'defective', 'lost', 'opening', 'adjustment'] as const).map(
		(value) => ({ value, label: reasonLabel(value) })
	);

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		const rounds = countOf(values.rounds, 1);
		errors = {};
		message = '';
		if (!values.reason) errors.reason = 'required';
		if (rounds === null) errors.rounds = 'invalid';
		if (!values.reason || rounds === null) return;
		const back = values.reason === 'adjustment' && values.direction === 'in';
		busy = true;
		try {
			const next = await api.bookMovement(box.id, {
				reason: values.reason as MovementReason,
				rounds: back ? rounds : -rounds,
				date: values.date || null,
				note: values.note.trim() || null
			});
			draft.saved();
			ondone(next);
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure) {
				errors = fieldErrors(failure);
				message = failureMessage(failure);
			}
		} finally {
			busy = false;
		}
	}
</script>

<form class="card" bind:this={form} onsubmit={submit} novalidate>
	<h2>{m.ammo_book()}</h2>
	<p class="muted">{remainingOf(box)}</p>
	<ChoiceGroup
		label={m.ammo_f_reason()}
		options={reasons}
		bind:value={values.reason}
		error={error('reason')}
	/>
	{#if values.reason === 'adjustment'}
		<ChoiceGroup
			label={m.ammo_f_direction()}
			options={[
				{ value: 'out', label: m.ammo_direction_out() },
				{ value: 'in', label: m.ammo_direction_in() }
			]}
			bind:value={values.direction}
		/>
	{/if}
	<Stepper label={m.ammo_f_rounds()} min={1} bind:value={values.rounds} error={error('rounds')} />
	<TextField label={m.items_disposal_date()} type="date" bind:value={values.date} />
	<TextField
		label={m.items_optional({
			label: values.reason === 'defective' ? m.ses_defect_cause() : m.items_disposal_remark()
		})}
		hint={values.reason === 'defective' ? m.ses_defect_cause_hint() : undefined}
		bind:value={values.note}
		error={error('note')}
		autocomplete="off"
		maxlength={500}
	/>
	{#if message}<p class="error" role="alert">{message}</p>{/if}
	<div class="actions">
		<Button type="submit" disabled={busy}>{m.ammo_book_submit()}</Button>
		<Button
			variant="plain"
			onclick={() => {
				draft.discard();
				oncancel();
			}}
		>
			{m.action_cancel()}
		</Button>
	</div>
</form>
