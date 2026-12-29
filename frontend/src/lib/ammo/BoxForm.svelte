<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import {
		api,
		fieldErrors,
		type AmmoBox,
		type BoxDetail,
		type TakenNumber
	} from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { FormDraft } from '#lib/draft.svelte.ts';
	import { rappenOf, rappenText } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button, NumberInput, TextField } from '#lib/ui/index.ts';
	import { failureHere } from './fail.ts';
	import TakenNumbers from './TakenNumbers.svelte';
	import { countOf } from './view.ts';

	interface Props {
		box: AmmoBox;
		userId: string;
		ondone: (next: BoxDetail) => void;
		oncancel: () => void;
	}

	let { box, userId, ondone, oncancel }: Props = $props();

	/** Editing a box: number, rounds, price and texts. What is left follows from the ledger. */
	let current = $state(untrack(() => box));
	const valuesOf = (from: AmmoBox) => ({
		version: String(from.version),
		box_no: String(from.box_no),
		rounds: String(from.rounds_initial),
		price: rappenText(from.price_rappen),
		lot_no: from.lot_no ?? '',
		article_no: from.article_no ?? '',
		url: from.url ?? '',
		note: from.note ?? ''
	});
	const draft = new FormDraft(
		untrack(() => userId),
		untrack(() => `ammo.box.${box.id}.edit`),
		untrack(() => valuesOf(box)),
		(stored, initial) => stored.version === initial.version
	);
	const values = $derived(draft.values);
	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});
	let taken = $state<TakenNumber[]>([]);
	let conflict = $state(false);
	let form = $state<HTMLFormElement>();
	onMount(() => form?.querySelector('input')?.focus());

	const error = (field: string) => (errors[field] ? fieldMessage(field, errors[field]) : undefined);
	const optional = (label: string) => m.items_optional({ label });

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		const number = countOf(values.box_no, 1, 999_999);
		const rounds = countOf(values.rounds, 1);
		const price = values.price.trim() === '' ? null : rappenOf(values.price);
		errors = {};
		taken = [];
		message = '';
		if (number === null) errors.box_no = 'invalid';
		if (rounds === null) errors.rounds_initial = 'invalid';
		if (price === null && values.price.trim() !== '') errors.price_rappen = 'invalid';
		if (number === null || rounds === null || Object.keys(errors).length > 0) {
			message = m.items_check_fields();
			return;
		}
		busy = true;
		try {
			const next = await api.updateAmmoBox(current.id, {
				box_no: number,
				rounds_initial: rounds,
				price_rappen: price,
				lot_no: values.lot_no.trim() || null,
				article_no: values.article_no.trim() || null,
				url: values.url.trim() || null,
				note: values.note.trim() || null,
				version: Number(values.version)
			});
			draft.saved(valuesOf(next.box));
			ondone(next);
		} catch (caught) {
			await fail(caught);
		} finally {
			busy = false;
		}
	}

	async function fail(caught: unknown) {
		const failure = await failureHere(caught);
		if (!failure) return;
		if (failure.kind === 'problem' && failure.code === 'version_conflict') {
			conflict = true;
			return;
		}
		errors = fieldErrors(failure);
		if (failure.kind === 'problem' && failure.code === 'box_number_taken') {
			taken = failure.taken ?? [];
		} else message = failureMessage(failure) || m.items_check_fields();
	}

	async function resolveConflict(keep: boolean) {
		try {
			current = (await api.ammoBox(current.id)).box;
			if (keep) values.version = String(current.version);
			else draft.saved(valuesOf(current));
			conflict = false;
		} catch (caught) {
			await fail(caught);
		}
	}
</script>

<form class="card" bind:this={form} onsubmit={submit} novalidate>
	<h2>{m.ammo_box_edit()}</h2>
	<div class="fields">
		<NumberInput
			label={m.ammo_f_box_no()}
			mode="numeric"
			decimals={0}
			bind:value={values.box_no}
			error={error('box_no')}
		/>
		<NumberInput
			label={m.ammo_f_rounds_per_box()}
			mode="numeric"
			decimals={0}
			bind:value={values.rounds}
			error={error('rounds_initial')}
		/>
	</div>
	<NumberInput
		label={optional(m.ammo_f_price_per_box())}
		unit="CHF"
		decimals={2}
		bind:value={values.price}
		error={error('price_rappen')}
	/>
	<TextField
		label={optional(m.ammo_f_lot())}
		bind:value={values.lot_no}
		error={error('lot_no')}
		autocomplete="off"
		maxlength={100}
	/>
	<TextField
		label={optional(m.items_f_article_no())}
		bind:value={values.article_no}
		error={error('article_no')}
		autocomplete="off"
		maxlength={100}
	/>
	<TextField
		label={optional(m.items_f_url())}
		type="url"
		inputmode="url"
		bind:value={values.url}
		error={error('url')}
		autocomplete="off"
		maxlength={500}
	/>
	<TextField
		label={optional(m.items_disposal_remark())}
		bind:value={values.note}
		error={error('note')}
		autocomplete="off"
		maxlength={1000}
	/>
	{#if taken.length > 0}<TakenNumbers {taken} lead={m.ammo_number_taken()} />{/if}
	{#if conflict}
		<div class="warning" role="alert">
			<p>{m.ammo_conflict()}</p>
			<div class="actions">
				<Button variant="tinted" onclick={() => resolveConflict(false)}>
					{m.items_conflict_load()}
				</Button>
				<Button variant="tinted" onclick={() => resolveConflict(true)}>
					{m.items_conflict_keep()}
				</Button>
			</div>
		</div>
	{/if}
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
	</div>
</form>
