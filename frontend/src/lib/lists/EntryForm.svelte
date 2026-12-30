<script lang="ts">
	import { onMount, tick, untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import {
		api,
		failureOf,
		fieldErrors,
		redirectFor,
		type Calibre,
		type Category,
		type Facility,
		type ItemKind,
		type ListEntry,
		type ListName,
		type Lists,
		type Vendor,
		type VendorKind
	} from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { FormDraft } from '#lib/draft.svelte.ts';
	import { decimalText, rappenOf, rappenText } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button, ChoiceGroup, NumberInput, Picker, TextField } from '#lib/ui/index.ts';
	import { mergeTargets } from './view.ts';

	interface Props {
		lists: Lists;
		list: ListName;
		/** The entry to edit; null for a new one. */
		entry: ListEntry | null;
		/** For a new category. */
		scope?: 'item' | 'ammo';
		/** The category of a new subcategory, the place of a new facility. */
		parentId?: string;
		userId: string;
		/** Loads the lists again. */
		reload: () => Promise<void>;
		/** Saved, merged or deleted: close, with this to say. */
		ondone: (notice: string) => void;
		oncancel: () => void;
	}

	let { lists, list, entry, scope, parentId, userId, reload, ondone, oncancel }: Props = $props();

	/** Everything typed or chosen, as text, so that the draft keeps it (src/lib/draft.ts). */
	type Values = Record<
		| 'name'
		| 'version'
		| 'hidden'
		| 'kind'
		| 'reusable'
		| 'vendorKind'
		| 'url'
		| 'note'
		| 'low'
		| 'aliases'
		| 'accepts'
		| 'rate',
		string
	>;

	function valuesOf(from: ListEntry | null): Values {
		const any = (from ?? {}) as Partial<Category & Vendor & Calibre & Facility> & {
			kind?: string | null;
		};
		return {
			name: any.name ?? '',
			version: String(any.version ?? 0),
			hidden: any.hidden ? 'yes' : 'no',
			kind: list === 'categories' ? (any.kind ?? 'other') : 'other',
			reusable: any.reusable ? 'yes' : 'no',
			vendorKind: list === 'vendors' ? (any.kind ?? 'shop') : 'shop',
			url: any.url ?? '',
			note: any.note ?? '',
			low: any.low_stock_rounds == null ? '' : String(any.low_stock_rounds),
			aliases: (any.aliases ?? []).join('\n'),
			accepts: (any.accepts ?? []).join(','),
			rate: rappenText(any.rate_rappen)
		};
	}

	// One form per entry: the caller keys it.
	const form = untrack(() => `list.${entry?.id ?? `new.${list}.${parentId ?? scope ?? ''}`}`);
	const draft = new FormDraft<Values>(
		untrack(() => userId),
		form,
		untrack(() => valuesOf(entry)),
		// A draft of an older version would undo what was saved since.
		(stored, initial) => stored.version === initial.version
	);
	const values = $derived(draft.values);

	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});
	let mergeInto = $state<string | null>(null);
	let confirmDelete = $state(false);
	let formElement = $state<HTMLFormElement>();

	const id = $props.id();
	const error = (field: string) => (errors[field] ? fieldMessage(field, errors[field]) : undefined);
	const isItemCategory = $derived(
		list === 'categories' && (entry ? (entry as Category).scope : scope) === 'item'
	);
	const isAmmoCategory = $derived(list === 'categories' && !isItemCategory);

	const calibre = (calibreId: string) => lists.calibres.find((c) => c.id === calibreId);
	const accepted = $derived(
		values.accepts
			.split(',')
			.map((calibreId) => calibre(calibreId))
			.filter((c): c is Calibre => c !== undefined)
	);
	const acceptable = $derived(
		lists.calibres
			.filter((c) => !c.hidden && c.id !== entry?.id && !accepted.includes(c))
			.map((c) => ({ id: c.id, label: c.name, aliases: c.aliases }))
	);
	const targets = $derived(
		entry
			? mergeTargets(lists, list, entry).map((other) => ({
					id: other.id,
					label: other.hidden ? `${other.name} (${m.lists_hidden_badge()})` : other.name,
					aliases: 'aliases' in other ? other.aliases : undefined
				}))
			: []
	);
	const target = $derived(targets.find((t) => t.id === mergeInto));

	onMount(() => {
		// Only a new entry: editing one must not open the phone's keyboard by itself.
		if (!entry) formElement?.querySelector('input')?.focus();
	});

	const setAccepted = (ids: string[]) => (values.accepts = ids.join(','));

	async function createAccepted(name: string): Promise<string | null> {
		message = '';
		errors = {};
		try {
			const made = await api.createCalibre({ name });
			await reload();
			await tick();
			return made.id;
		} catch (caught) {
			const failure = failureOf(caught);
			const rejected = fieldErrors(failure);
			errors = rejected.name ? { accepts: rejected.name } : {};
			message = failureMessage(failure);
			return null;
		}
	}

	async function fail(caught: unknown) {
		const failure = failureOf(caught);
		const to = redirectFor(failure);
		if (to) {
			await goto(resolve(to), { invalidateAll: true });
			return;
		}
		errors = fieldErrors(failure);
		message = failureMessage(failure);
		if (failure.kind === 'problem' && failure.code === 'version_conflict') {
			await reload();
			await tick();
			draft.saved(valuesOf(entry));
		}
	}

	/** The low-stock threshold, or undefined when it is no whole number. */
	function rounds(): number | null | undefined {
		if (values.low.trim() === '') return null;
		const text = decimalText(values.low);
		return text !== null && /^\d{1,7}$/.test(text) ? Number(text) : undefined;
	}

	/** The rate per hour in Rappen, or undefined when it is no amount. */
	function rate(): number | null | undefined {
		if (values.rate.trim() === '') return null;
		return rappenOf(values.rate) ?? undefined;
	}

	async function save() {
		const name = values.name;
		const hidden = values.hidden === 'yes';
		const version = Number(values.version);
		const reusable = values.reusable === 'yes';
		const vendor = {
			name,
			kind: values.vendorKind as VendorKind,
			url: values.url || null,
			note: values.note || null
		};
		switch (list) {
			case 'categories':
				if (entry)
					await api.updateCategory(entry.id, {
						name,
						hidden,
						version,
						reusable: isAmmoCategory ? reusable : null
					});
				else if (isItemCategory)
					await api.createCategory({ scope: 'item', name, kind: values.kind as ItemKind });
				else await api.createCategory({ scope: 'ammo', name, reusable });
				break;
			case 'subcategories':
				if (entry) await api.updateSubcategory(entry.id, { name, hidden, version });
				else await api.createSubcategory({ category_id: parentId ?? '', name });
				break;
			case 'manufacturers':
				if (entry) await api.updateManufacturer(entry.id, { name, hidden, version });
				else await api.createManufacturer({ name });
				break;
			case 'vendors':
				if (entry) await api.updateVendor(entry.id, { ...vendor, hidden, version });
				else await api.createVendor(vendor);
				break;
			case 'calibres': {
				const body = {
					name,
					low_stock_rounds: rounds() ?? null,
					note: values.note || null,
					aliases: values.aliases.split('\n').filter((line) => line.trim() !== ''),
					accepts: accepted.map((c) => c.id)
				};
				if (entry) await api.updateCalibre(entry.id, { ...body, hidden, version });
				else await api.createCalibre(body);
				break;
			}
			case 'places': {
				const body = { name, note: values.note || null };
				if (entry) await api.updatePlace(entry.id, { ...body, hidden, version });
				else await api.createPlace(body);
				break;
			}
			case 'facilities': {
				const body = { name, rate_rappen: rate() ?? null, note: values.note || null };
				if (entry) await api.updateFacility(entry.id, { ...body, hidden, version });
				else await api.createFacility({ ...body, place_id: parentId ?? '' });
				break;
			}
		}
	}

	async function act(action: () => Promise<void>, notice: string) {
		busy = true;
		message = '';
		errors = {};
		try {
			await action();
			draft.saved();
			await reload();
			ondone(notice);
		} catch (caught) {
			await fail(caught);
		} finally {
			busy = false;
		}
	}

	function submit(event: SubmitEvent) {
		event.preventDefault();
		if (list === 'calibres' && rounds() === undefined) {
			errors = { low_stock_rounds: 'invalid' };
			return;
		}
		if (list === 'facilities' && rate() === undefined) {
			errors = { rate_rappen: 'invalid' };
			return;
		}
		void act(save, m.lists_saved());
	}

	function cancel() {
		draft.discard();
		oncancel();
	}

	const kinds: { value: ItemKind; label: string }[] = [
		{ value: 'shooting', label: m.lists_kind_shooting() },
		{ value: 'blade', label: m.lists_kind_blade() },
		{ value: 'tool', label: m.lists_kind_tool() },
		{ value: 'accessory', label: m.lists_kind_accessory() },
		{ value: 'other', label: m.lists_kind_other() }
	];
	const vendorKinds: { value: VendorKind; label: string }[] = [
		{ value: 'shop', label: m.lists_vendor_shop() },
		{ value: 'club', label: m.lists_vendor_club() },
		{ value: 'person', label: m.lists_vendor_person() },
		{ value: 'other', label: m.lists_vendor_other() }
	];
</script>

<div class="entry">
	<form bind:this={formElement} onsubmit={submit} novalidate>
		<TextField
			label={m.lists_name()}
			bind:value={values.name}
			error={error('name')}
			autocomplete="off"
			maxlength={100}
			required
		/>
		{#if !entry && isItemCategory}
			<ChoiceGroup
				label={m.lists_kind()}
				options={kinds}
				bind:value={values.kind}
				hint={m.lists_kind_hint()}
				error={error('kind')}
			/>
		{/if}
		{#if isAmmoCategory}
			<ChoiceGroup
				label={m.lists_reusable()}
				options={[
					{ value: 'no', label: m.lists_reusable_no() },
					{ value: 'yes', label: m.lists_reusable_yes() }
				]}
				bind:value={values.reusable}
			/>
		{/if}
		{#if list === 'vendors'}
			<ChoiceGroup
				label={m.lists_vendor_kind()}
				options={vendorKinds}
				bind:value={values.vendorKind}
			/>
			<TextField
				label={m.lists_url()}
				type="url"
				bind:value={values.url}
				error={error('url')}
				maxlength={500}
			/>
		{/if}
		{#if list === 'calibres'}
			<div class="area">
				<label for="{id}-aliases">{m.lists_aliases()}</label>
				<textarea
					id="{id}-aliases"
					rows="3"
					autocomplete="off"
					spellcheck="false"
					aria-invalid={errors.aliases ? 'true' : undefined}
					aria-describedby={errors.aliases ? `${id}-aliases-error` : undefined}
					bind:value={values.aliases}></textarea>
				{#if errors.aliases}
					<p id="{id}-aliases-error" class="error">{error('aliases')}</p>
				{/if}
			</div>
			<NumberInput
				label={m.lists_low_stock()}
				unit={m.lists_rounds_unit()}
				mode="numeric"
				decimals={0}
				bind:value={values.low}
				error={error('low_stock_rounds')}
			/>
			<fieldset>
				<legend>{m.lists_accepts()}</legend>
				<ul class="chips">
					{#each accepted as other (other.id)}
						<li>
							<Button
								variant="tinted"
								aria-label={m.lists_accepts_remove({ name: other.name })}
								onclick={() =>
									setAccepted(accepted.filter((c) => c.id !== other.id).map((c) => c.id))}
							>
								{other.name} <span aria-hidden="true">×</span>
							</Button>
						</li>
					{/each}
				</ul>
				<Picker
					label={m.lists_accepts_add()}
					options={acceptable}
					onpick={(picked) => setAccepted([...accepted.map((c) => c.id), picked])}
					oncreate={createAccepted}
					error={error('accepts')}
				/>
			</fieldset>
		{/if}
		{#if list === 'facilities'}
			<NumberInput
				label={m.lists_rate()}
				unit="CHF"
				decimals={2}
				bind:value={values.rate}
				error={error('rate_rappen')}
			/>
		{/if}
		{#if list === 'vendors' || list === 'calibres' || list === 'places' || list === 'facilities'}
			<TextField
				label={m.lists_note()}
				bind:value={values.note}
				error={error('note')}
				maxlength={500}
			/>
		{/if}
		{#if entry}
			<ChoiceGroup
				label={m.lists_visibility()}
				options={[
					{ value: 'no', label: m.lists_visible() },
					{ value: 'yes', label: m.lists_hidden() }
				]}
				bind:value={values.hidden}
			/>
		{/if}
		{#if message}<p class="error" role="alert">{message}</p>{/if}
		<div class="actions">
			<Button variant="tinted" onclick={cancel}>{m.action_cancel()}</Button>
			<Button type="submit" disabled={busy}>{m.lists_save()}</Button>
		</div>
	</form>

	{#if entry}
		<div class="more">
			{#if targets.length > 0}
				<Picker
					label={m.lists_merge_into()}
					options={targets}
					selected={mergeInto ?? undefined}
					onpick={(picked) => {
						mergeInto = picked;
						confirmDelete = false;
					}}
				/>
			{/if}
			{#if target}
				<p class="warning" role="alert">
					{m.lists_merge_confirm({ from: entry.name, into: target.label })}
				</p>
				<div class="actions">
					<Button variant="tinted" onclick={() => (mergeInto = null)}>{m.action_cancel()}</Button>
					<Button
						variant="danger"
						disabled={busy}
						onclick={() => act(() => api.mergeEntry(list, entry.id, target.id), m.lists_merged())}
					>
						{m.lists_merge_submit()}
					</Button>
				</div>
			{:else if confirmDelete}
				<p class="warning" role="alert">{m.lists_delete_confirm({ name: entry.name })}</p>
				<div class="actions">
					<Button variant="tinted" onclick={() => (confirmDelete = false)}>
						{m.action_cancel()}
					</Button>
					<Button
						variant="danger"
						disabled={busy}
						onclick={() => act(() => api.deleteEntry(list, entry.id), m.lists_deleted())}
					>
						{m.lists_delete_submit()}
					</Button>
				</div>
			{:else}
				<Button variant="danger" onclick={() => (confirmDelete = true)}>{m.lists_delete()}</Button>
			{/if}
		</div>
	{/if}
</div>

<style>
	.entry,
	form,
	.more,
	.area {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.entry {
		padding-block: var(--space-3);
	}
	.area {
		gap: var(--space-1);
	}
	label,
	legend {
		font-size: var(--text-footnote);
		color: var(--muted);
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
	fieldset {
		min-width: 0;
		margin: 0;
		padding: 0;
		border: 0;
	}
	legend {
		padding: 0;
	}
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		margin: var(--space-1) 0;
		padding: 0;
		list-style: none;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.more {
		padding-top: var(--space-3);
		border-top: 1px solid var(--border);
	}
	.warning {
		padding: var(--space-3);
		border-radius: var(--radius-control);
		background: var(--warn-bg);
		color: var(--warn);
	}
	.error {
		font-size: var(--text-footnote);
		color: var(--danger);
	}
</style>
