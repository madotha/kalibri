<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import { api, fieldErrors, type AmmoBox } from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { FormDraft } from '#lib/draft.svelte.ts';
	import { formatCount } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { Button, Stepper, TextField } from '#lib/ui/index.ts';
	import { failureHere } from './fail.ts';
	import { countedBoxes, readCounts, type Counted } from './view.ts';

	interface Props {
		typeId: string;
		userId: string;
		ondone: () => Promise<void>;
		oncancel: () => void;
	}

	let { typeId, userId, ondone, oncancel }: Props = $props();

	/**
	 * One stepper per box. Kept as a draft, each typed count with what the page showed then: a box that changed meanwhile
	 * is refused (`409 stock_changed`), shown anew, and booked only when "Speichern" is pressed again.
	 */
	const draft = new FormDraft(
		untrack(() => userId),
		untrack(() => `ammo.count.${typeId}`),
		{ counts: '{}', note: '' }
	);
	const values = $derived(draft.values);
	const counts = $derived(readCounts(values.counts));

	let boxes = $state<AmmoBox[] | null>(null);
	let showEmpty = $state(false);
	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});

	async function load() {
		try {
			const all = await api.ammoBoxes({ ammo_type_id: typeId, state: 'all' });
			boxes = all.sort((a, b) => a.box_no - b.box_no);
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure) message = failureMessage(failure);
		}
	}
	onMount(load);
	// Only what the boxes hold: what is typed stays.
	onPullRefresh(load);

	/** Boxes with rounds left, all with "Leere zeigen", and every box with a typed count. */
	const shown = $derived(
		(boxes ?? []).filter((box) => showEmpty || box.rounds_remaining > 0 || counts[box.id])
	);
	const set = (next: Record<string, Counted>) => (values.counts = JSON.stringify(next));
	const type = (box: AmmoBox, counted: string) =>
		set({
			...counts,
			[box.id]: { counted, before: counts[box.id]?.before ?? box.rounds_remaining }
		});

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (busy || !boxes) return;
		const built = countedBoxes(boxes, counts);
		errors = built.errors;
		message = '';
		if (Object.keys(built.errors).length > 0) {
			message = m.items_check_fields();
			return;
		}
		if (built.counted.length === 0) {
			message = m.ammo_count_nothing();
			return;
		}
		busy = true;
		try {
			await api.stockCount(typeId, { boxes: built.counted, note: values.note.trim() || null });
			draft.saved();
			await ondone();
		} catch (caught) {
			const failure = await failureHere(caught);
			if (!failure) return;
			if (failure.kind === 'problem' && failure.code === 'stock_changed') {
				await load();
				set(
					Object.fromEntries(
						Object.entries(counts).flatMap(([id, typed]) => {
							const box = boxes?.find((b) => b.id === id);
							return box ? [[id, { ...typed, before: box.rounds_remaining }]] : [];
						})
					)
				);
			} else {
				errors = Object.fromEntries(
					Object.entries(fieldErrors(failure)).map(([field, code]) => {
						const index = /^boxes\[(\d+)\]/.exec(field)?.[1];
						return [index === undefined ? field : built.counted[Number(index)].box_id, code];
					})
				);
			}
			message = failureMessage(failure) || m.items_check_fields();
		} finally {
			busy = false;
		}
	}
</script>

{#if boxes}
	<form onsubmit={submit} novalidate>
		<label class="check">
			<input type="checkbox" bind:checked={showEmpty} />
			<span>{m.ammo_show_empty()}</span>
		</label>
		{#if shown.length === 0}<p class="muted">{m.ammo_no_boxes()}</p>{/if}
		{#each shown as box (box.id)}
			<div class="card">
				<Stepper
					label={m.ammo_box_named({ number: `#${box.box_no}` })}
					max={box.rounds_initial}
					unit={m.lists_rounds_unit()}
					hint={m.ammo_count_stored({
						remaining: formatCount(box.rounds_remaining),
						initial: formatCount(box.rounds_initial)
					})}
					error={errors[box.id] ? fieldMessage('counted', errors[box.id]) : undefined}
					bind:value={
						() => counts[box.id]?.counted ?? String(box.rounds_remaining),
						(value) => type(box, value)
					}
				/>
			</div>
		{/each}
		<TextField
			label={m.items_optional({ label: m.items_disposal_remark() })}
			bind:value={values.note}
			autocomplete="off"
			maxlength={500}
		/>
		{#if message}<p class="error" role="alert">{message}</p>{/if}
		<div class="bar">
			<Button type="submit" disabled={busy}>{m.ammo_count_save()}</Button>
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
{:else if message}
	<p class="error" role="alert">{message}</p>
{:else}
	<p role="status">{m.setup_loading()}</p>
{/if}
