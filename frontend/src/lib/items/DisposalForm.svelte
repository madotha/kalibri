<script lang="ts">
	import { untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import {
		api,
		failureOf,
		fieldErrors,
		redirectFor,
		type DisposalKind,
		type Item
	} from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { FormDraft } from '#lib/draft.svelte.ts';
	import { rappenOf } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button, ChoiceGroup, NumberInput, TextField } from '#lib/ui/index.ts';
	import { DISPOSAL_KINDS, disposalLabel, today } from './view.ts';

	interface Props {
		item: Item;
		userId: string;
		/** A weapon's accessories: each one goes with it or stays. */
		accessories?: { id: string; name: string; borrowed: boolean }[];
		/** Disposed: the item as it is now. */
		ondone: (item: Item) => void;
		oncancel: () => void;
		/** The item changed meanwhile (409): load it again. */
		onconflict: () => Promise<void>;
	}

	let { item, userId, accessories = [], ondone, oncancel, onconflict }: Props = $props();

	/**
	 * "Veräussern" (concept/flows.md 5.4): kind, date, price, buyer and remark. Buyer and remark are class A: held in
	 * memory only, never in the draft, which keeps the rest.
	 */
	const draft = new FormDraft(
		untrack(() => userId),
		untrack(() => `item.${item.id}.disposal`),
		{ kind: '', date: today(), price: '', going: '' }
	);
	const values = $derived(draft.values);
	let buyer = $state('');
	let remark = $state('');
	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});

	const id = $props.id();
	/** The server names the kind `kind`; the sentence is about disposals (`disposal_kind`). */
	const error = (field: string) =>
		errors[field]
			? fieldMessage(field === 'kind' ? 'disposal_kind' : field, errors[field])
			: undefined;
	const kinds = $derived(
		DISPOSAL_KINDS.filter((kind) => kind !== 'returned' || item.ownership === 'borrowed').map(
			(kind) => ({ value: kind, label: disposalLabel(kind) })
		)
	);

	/** Only a borrowed item goes back, the accessories along with it too. */
	const offered = $derived(accessories.filter((a) => values.kind !== 'returned' || a.borrowed));
	const going = $derived(values.going.split(',').filter((id) => offered.some((a) => a.id === id)));
	const toggle = (accessory: string, on: boolean) =>
		(values.going = [...going.filter((id) => id !== accessory), ...(on ? [accessory] : [])].join(
			','
		));

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		const price = values.price.trim() === '' ? null : rappenOf(values.price);
		errors = {};
		if (!values.kind) errors.kind = 'required';
		if (!values.date) errors.date = 'required';
		if (price === null && values.price.trim() !== '') errors.price_rappen = 'invalid';
		if (Object.keys(errors).length > 0) {
			message = m.items_check_fields();
			return;
		}
		busy = true;
		message = '';
		try {
			const disposed = await api.dispose(item.id, {
				kind: values.kind as DisposalKind,
				date: values.date,
				price_rappen: price,
				buyer: buyer.trim() || null,
				note: remark.trim() || null,
				accessory_ids: going,
				version: item.version
			});
			draft.discard();
			buyer = '';
			remark = '';
			ondone(disposed);
		} catch (caught) {
			const failure = failureOf(caught);
			const to = redirectFor(failure);
			if (to) {
				await goto(resolve(to), { invalidateAll: true });
				return;
			}
			if (failure.kind === 'problem' && failure.code === 'mount_changed') {
				await onconflict();
				message = failureMessage(failure);
				return;
			}
			if (failure.kind === 'problem' && failure.code === 'version_conflict') {
				// What is typed stays; the item is shown as it is now, and the next tap disposes of that one.
				await onconflict();
				message = m.items_conflict_disposal();
				return;
			}
			const rejected = fieldErrors(failure);
			errors = rejected.note ? { ...rejected, remark: rejected.note } : rejected;
			message = failureMessage(failure) || m.items_check_fields();
		} finally {
			busy = false;
		}
	}

	function cancel() {
		draft.discard();
		buyer = '';
		remark = '';
		oncancel();
	}
</script>

<form class="disposal" onsubmit={submit} novalidate aria-labelledby="{id}-title">
	<h2 id="{id}-title">{m.items_dispose()}</h2>
	<ChoiceGroup
		label={m.items_disposal_kind()}
		options={kinds}
		bind:value={values.kind}
		error={error('kind')}
	/>
	<TextField
		label={m.items_disposal_date()}
		type="date"
		bind:value={values.date}
		error={error('date')}
		required
	/>
	<NumberInput
		label={m.items_optional({ label: m.items_disposal_price() })}
		unit="CHF"
		decimals={2}
		bind:value={values.price}
		error={error('price_rappen')}
	/>
	<TextField
		label={m.items_optional({ label: m.items_disposal_buyer() })}
		bind:value={buyer}
		error={error('buyer')}
		hint={m.items_secret_hint()}
		autocomplete="off"
		maxlength={100}
	/>
	<div class="area">
		<label for="{id}-remark">{m.items_optional({ label: m.items_disposal_remark() })}</label>
		<textarea
			id="{id}-remark"
			rows="3"
			autocomplete="off"
			maxlength={1000}
			aria-describedby="{id}-remark-hint"
			aria-invalid={errors.remark ? 'true' : undefined}
			bind:value={remark}></textarea>
		{#if errors.remark}<p class="error">{error('remark')}</p>{/if}
		<p id="{id}-remark-hint" class="hint">{m.items_secret_hint()}</p>
	</div>
	{#if offered.length > 0}
		<fieldset aria-describedby="{id}-going-hint">
			<legend>{m.items_disposal_accessories()}</legend>
			{#each offered as accessory (accessory.id)}
				<label class="check">
					<input
						type="checkbox"
						checked={going.includes(accessory.id)}
						onchange={(event) => toggle(accessory.id, event.currentTarget.checked)}
					/>
					<span>{m.items_disposal_goes({ name: accessory.name })}</span>
				</label>
			{/each}
			<p id="{id}-going-hint" class="hint">{m.items_disposal_accessories_hint()}</p>
		</fieldset>
	{/if}
	{#if message}<p class="error" role="alert">{message}</p>{/if}
	<div class="actions">
		<Button type="submit" variant="danger" disabled={busy}>{m.items_disposal_submit()}</Button>
		<Button variant="tinted" onclick={cancel}>{m.action_cancel()}</Button>
	</div>
</form>

<style>
	.disposal,
	.area {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.area {
		gap: var(--space-1);
	}
	h2 {
		font-size: var(--text-title);
	}
	label,
	legend,
	.hint {
		font-size: var(--text-footnote);
		color: var(--muted);
	}
	fieldset {
		min-width: 0;
		margin: 0;
		padding: 0;
		border: 0;
	}
	legend {
		padding: 0;
	}
	.check {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		min-height: var(--tap);
		color: var(--text);
		font-size: var(--text-body);
		cursor: pointer;
		overflow-wrap: anywhere;
	}
	.check input {
		flex: none;
		width: 1.375rem;
		height: 1.375rem;
		margin: 0;
		accent-color: var(--primary);
	}
	textarea {
		width: 100%;
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--field-border);
		border-radius: var(--radius-control);
		background: var(--surface);
		color: var(--text);
		font: inherit;
		font-size: var(--input-size);
		resize: vertical;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.error {
		font-size: var(--text-footnote);
		color: var(--danger);
	}
</style>
