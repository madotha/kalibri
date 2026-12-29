<script lang="ts">
	import { tick, untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import {
		api,
		failureOf,
		fieldErrors,
		redirectFor,
		type Item,
		type Lists
	} from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { FormDraft } from '#lib/draft.svelte.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button, ChoiceGroup, NumberInput, Picker, TextField } from '#lib/ui/index.ts';
	import { discreet } from '#lib/discreet.svelte.ts';
	import {
		hasCalibres,
		itemName,
		itemInput,
		itemValues,
		nextValues,
		type ItemSecrets,
		type ItemValues
	} from './view.ts';

	interface Props {
		lists: Lists;
		/** The item to edit; null for a new one. */
		item: Item | null;
		userId: string;
		/** A new item: the weapons an accessory can be assigned to. */
		weapons?: Item[];
		/** A new item started from a weapon's page: an accessory on it. */
		host?: string;
		/** Loads the lists again (after a picker made an entry). */
		reload: () => Promise<void>;
		/** Saved; `next`: "Speichern und nächster", the form stays for the next item. */
		onsaved: (saved: Item, next: boolean) => void;
		oncancel: () => void;
	}

	let { lists, item, userId, weapons = [], host = '', reload, onsaved, oncancel }: Props = $props();

	/**
	 * The item form in two parts, "Was" and "Kauf" (concept/flows.md 5.1). What is typed is kept as a draft on this
	 * device (src/lib/draft.svelte.ts), except the class A fields (serial number, notes, lender): those are held in
	 * `secrets`, in memory only, and must be typed again after a reload. Editing, a stored class A value is not shown: it
	 * stays as it is unless something is typed, or it is loaded into the field to change or clear it.
	 */
	let current = $state(untrack(() => item));
	const form = untrack(() =>
		item ? `item.${item.id}` : host ? `item.new.on.${host}` : 'item.new'
	);
	/** From a weapon's page: the first Art that is an accessory, on that weapon. */
	const start = untrack(() =>
		item || !host
			? itemValues(item)
			: {
					...itemValues(null),
					category_id: lists.categories.find((c) => c.kind === 'accessory' && !c.hidden)?.id ?? '',
					mount_host_id: host
				}
	);
	const draft = new FormDraft<ItemValues>(
		untrack(() => userId),
		form,
		start,
		// A draft typed over an older version would undo what was saved since.
		(stored, initial) => stored.version === initial.version
	);
	const values = $derived(draft.values);

	type SecretField = keyof ItemSecrets;
	const emptySecrets = (): ItemSecrets => ({ serial_number: '', notes: '', lender: '' });
	let secrets = $state<ItemSecrets>(emptySecrets());
	/** Stored values loaded into their field: only then does an empty field clear the value. */
	let loaded = $state<Record<SecretField, boolean>>({
		serial_number: false,
		notes: false,
		lender: false
	});
	let secretNote = $state<Partial<Record<SecretField, string>>>({});
	/** Other items with the serial number typed: a hint, not an error. */
	let duplicates = $state<Item[]>([]);

	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});
	let conflict = $state(false);
	let conflictKept = $state(false);

	const id = $props.id();
	/** A picker's new entry is rejected for its name: the sentence is that of the lists (`name`). */
	let pickerErrors = $state<Record<string, string>>({});
	const error = (field: string) =>
		pickerErrors[field]
			? fieldMessage('name', pickerErrors[field])
			: errors[field]
				? fieldMessage(field, errors[field])
				: undefined;
	const optional = (label: string) => m.items_optional({ label });

	const category = $derived(lists.categories.find((c) => c.id === values.category_id));
	const kind = $derived(category?.kind ?? null);
	const shooting = $derived(kind === 'shooting');
	const borrowed = $derived(values.ownership === 'borrowed');

	const visible = <T extends { id: string; name: string; hidden: boolean }>(
		entries: T[],
		keep: string
	) => entries.filter((e) => !e.hidden || e.id === keep).map((e) => ({ id: e.id, label: e.name }));
	const categories = $derived(
		visible(
			lists.categories.filter((c) => c.scope === 'item'),
			values.category_id
		)
	);
	const subcategories = $derived(
		visible(
			lists.subcategories.filter((s) => s.category_id === values.category_id),
			values.subcategory_id
		)
	);
	const manufacturers = $derived(visible(lists.manufacturers, values.manufacturer_id));
	const vendors = $derived(visible(lists.vendors, values.vendor_id));
	const chosenCalibres = $derived(
		values.calibre_ids
			.split(',')
			.map((calibreId) => lists.calibres.find((c) => c.id === calibreId))
			.filter((c) => c !== undefined)
	);
	const calibreOptions = $derived(
		lists.calibres
			.filter((c) => !c.hidden && !chosenCalibres.includes(c))
			.map((c) => ({ id: c.id, label: c.name, aliases: c.aliases }))
	);

	const stored = (field: SecretField): boolean =>
		current !== null &&
		{
			serial_number: current.has_serial_number,
			notes: current.has_notes,
			lender: current.has_lender
		}[field];

	function pickCategory(picked: string) {
		if (picked === values.category_id) return;
		values.category_id = picked;
		values.subcategory_id = '';
		const next = lists.categories.find((c) => c.id === picked)?.kind;
		if (!hasCalibres(next)) values.calibre_ids = '';
	}

	/** Makes a list entry from a picker; the lists are loaded again so that it shows. */
	async function made(field: string, make: () => Promise<{ id: string }>): Promise<string | null> {
		message = '';
		pickerErrors = {};
		try {
			const entry = await make();
			await reload();
			await tick();
			return entry.id;
		} catch (caught) {
			const failure = failureOf(caught);
			const rejected = fieldErrors(failure);
			if (rejected.name) pickerErrors = { [field]: rejected.name };
			message = failureMessage(failure);
			return null;
		}
	}

	/** Loads a stored class A value into its field, to change or clear it. It stays in memory only. */
	async function load(field: SecretField) {
		if (!current) return;
		secretNote = { ...secretNote, [field]: m.items_reveal_loading() };
		try {
			const revealed = (await api.itemSensitive(current.id))[field];
			if (revealed?.state === 'readable') {
				secrets[field] = revealed.value;
				secretNote = { ...secretNote, [field]: '' };
			} else {
				secretNote = {
					...secretNote,
					[field]: revealed ? m.items_unreadable_retype() : m.items_none()
				};
			}
			loaded[field] = true;
		} catch (caught) {
			const failure = failureOf(caught);
			secretNote = {
				...secretNote,
				[field]:
					failure.kind === 'retry' && failure.status === 429
						? m.items_reveal_wait({ seconds: failure.seconds ?? 30 })
						: failureMessage(failure)
			};
		}
	}

	/** Points out other items with the serial number typed (concept/flows.md 5.1, step 3). */
	async function checkSerial() {
		const typed = secrets.serial_number.trim();
		duplicates = [];
		if (typed === '') return;
		try {
			const { item_ids } = await api.serialSearch(typed);
			const others = item_ids.filter((other) => other !== current?.id).slice(0, 3);
			duplicates = await Promise.all(others.map((other) => api.item(other)));
		} catch {
			// Only a hint: without it (data key closed, no connection) the form works as before.
		}
	}

	/** What goes with the request: an untouched stored value is left out, so it stays. */
	function secretsToSend(): Partial<ItemSecrets> {
		const out: Partial<ItemSecrets> = {};
		for (const field of ['serial_number', 'notes', 'lender'] as const) {
			const typed = secrets[field];
			if (stored(field) && !loaded[field] && typed.trim() === '') continue;
			if (!stored(field) && typed.trim() === '') continue;
			out[field] = typed;
		}
		return out;
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		const next = (event.submitter as HTMLButtonElement | null)?.value === 'next';
		const built = itemInput(values, secretsToSend(), kind, current === null);
		errors = built.errors;
		pickerErrors = {};
		message = '';
		if (Object.keys(built.errors).length > 0) {
			message = m.items_check_fields();
			return;
		}
		busy = true;
		try {
			const saved = current
				? await api.updateItem(current.id, built.input)
				: await api.createItem(built.input);
			draft.saved(next ? nextValues(values) : itemValues(saved));
			secrets = emptySecrets();
			loaded = { serial_number: false, notes: false, lender: false };
			duplicates = [];
			conflict = false;
			onsaved(saved, next);
		} catch (caught) {
			await fail(caught);
		} finally {
			busy = false;
		}
	}

	async function fail(caught: unknown) {
		const failure = failureOf(caught);
		const to = redirectFor(failure);
		if (to) {
			await goto(resolve(to), { invalidateAll: true });
			return;
		}
		if (failure.kind === 'problem' && failure.code === 'version_conflict') {
			// Never overwritten silently: the person decides.
			conflict = true;
			conflictKept = false;
			return;
		}
		errors = fieldErrors(failure);
		message = failureMessage(failure) || m.items_check_fields();
	}

	/** The version conflict: the stored version replaces what was typed. */
	async function takeStored() {
		if (!current) return;
		try {
			current = await api.item(current.id);
			draft.saved(itemValues(current));
			secrets = emptySecrets();
			loaded = { serial_number: false, notes: false, lender: false };
			conflict = false;
		} catch (caught) {
			await fail(caught);
		}
	}

	/** The version conflict: what was typed stays; the next "Speichern" replaces the other change, knowingly. */
	async function keepMine() {
		if (!current) return;
		try {
			const fresh = await api.item(current.id);
			current = fresh;
			values.version = String(fresh.version);
			conflict = false;
			conflictKept = true;
		} catch (caught) {
			await fail(caught);
		}
	}

	function cancel() {
		draft.discard();
		secrets = emptySecrets();
		oncancel();
	}

	const ownershipOptions = [
		{ value: 'own', label: m.items_own() },
		{ value: 'borrowed', label: m.items_borrowed() }
	];
	const conditionOptions = [
		{ value: '', label: m.items_condition_unknown() },
		{ value: 'new', label: m.items_condition_new() },
		{ value: 'used', label: m.items_condition_used() }
	];
</script>

{#snippet clearable(label: string, field: keyof ItemValues)}
	{#if values[field]}
		<Button
			variant="tinted"
			aria-label={m.items_clear({ label })}
			onclick={() => (values[field] = '')}
		>
			<span aria-hidden="true">×</span>
		</Button>
	{/if}
{/snippet}

{#snippet secret(field: SecretField, label: string, multiline: boolean)}
	<div class="area">
		<label for="{id}-{field}">{optional(label)}</label>
		{#if multiline}
			<textarea
				id="{id}-{field}"
				rows="3"
				autocomplete="off"
				spellcheck="false"
				aria-invalid={errors[field] ? 'true' : undefined}
				aria-describedby="{id}-{field}-hint"
				bind:value={secrets[field]}></textarea>
		{:else}
			<input
				id="{id}-{field}"
				type="text"
				autocomplete="off"
				autocapitalize="characters"
				spellcheck="false"
				aria-invalid={errors[field] ? 'true' : undefined}
				aria-describedby="{id}-{field}-hint"
				bind:value={secrets[field]}
				onblur={field === 'serial_number' ? checkSerial : undefined}
			/>
		{/if}
		{#if errors[field]}<p class="error">{error(field)}</p>{/if}
		<p id="{id}-{field}-hint" class="hint">
			{stored(field) && !loaded[field] ? m.items_secret_stored() : m.items_secret_hint()}
		</p>
		{#if secretNote[field]}<p class="hint" role="status">{secretNote[field]}</p>{/if}
		{#if stored(field) && !loaded[field]}
			<Button
				variant="tinted"
				aria-label={m.items_secret_load_named({ label })}
				onclick={() => load(field)}
			>
				{m.items_secret_load()}
			</Button>
		{/if}
	</div>
{/snippet}

<form class="item-form" onsubmit={submit} novalidate>
	<section aria-labelledby="{id}-what">
		<h2 id="{id}-what">{m.items_part_what()}</h2>
		<Picker
			label={m.items_f_category()}
			options={categories}
			selected={values.category_id}
			onpick={pickCategory}
			error={error('category_id')}
			hint={m.items_category_hint()}
		/>
		{#if values.category_id}
			<div class="pick">
				<Picker
					label={optional(m.items_f_subcategory())}
					options={subcategories}
					selected={values.subcategory_id}
					onpick={(picked) => (values.subcategory_id = picked)}
					oncreate={(name) =>
						made('subcategory_id', () =>
							api.createSubcategory({ category_id: values.category_id, name })
						)}
					error={error('subcategory_id')}
				/>
				{@render clearable(m.items_f_subcategory(), 'subcategory_id')}
			</div>
		{/if}
		<div class="pick">
			<Picker
				label={optional(m.items_f_manufacturer())}
				options={manufacturers}
				selected={values.manufacturer_id}
				onpick={(picked) => (values.manufacturer_id = picked)}
				oncreate={(name) => made('manufacturer_id', () => api.createManufacturer({ name }))}
				error={error('manufacturer_id')}
			/>
			{@render clearable(m.items_f_manufacturer(), 'manufacturer_id')}
		</div>
		<TextField
			label={m.items_f_model()}
			bind:value={values.model}
			error={error('model')}
			autocomplete="off"
			maxlength={100}
			required
		/>
		{#if hasCalibres(kind)}
			<fieldset>
				<legend>{m.items_f_calibres()}</legend>
				{#if chosenCalibres.length > 0}
					<ul class="chips">
						{#each chosenCalibres as chosen (chosen.id)}
							<li>
								<Button
									variant="tinted"
									aria-label={m.items_calibre_remove({ name: chosen.name })}
									onclick={() =>
										(values.calibre_ids = chosenCalibres
											.filter((c) => c.id !== chosen.id)
											.map((c) => c.id)
											.join(','))}
								>
									{chosen.name} <span aria-hidden="true">×</span>
								</Button>
							</li>
						{/each}
					</ul>
				{/if}
				<Picker
					label={m.items_calibre_add()}
					options={calibreOptions}
					onpick={(picked) =>
						(values.calibre_ids = [...chosenCalibres.map((c) => c.id), picked].join(','))}
					oncreate={(name) => made('calibre_ids', () => api.createCalibre({ name }))}
					error={error('calibre_ids')}
					hint={chosenCalibres.length > 1 ? m.items_calibre_primary_hint() : undefined}
				/>
			</fieldset>
		{/if}
		{#if current === null && kind === 'accessory'}
			<div class="pick">
				<Picker
					label={optional(m.mount_title())}
					options={weapons.map((w) => ({ id: w.id, label: itemName(w, lists, discreet.on) }))}
					selected={values.mount_host_id}
					onpick={(picked) => (values.mount_host_id = picked)}
					error={errors.mount ? fieldMessage('mount', errors.mount) : undefined}
				/>
				{@render clearable(m.mount_title(), 'mount_host_id')}
			</div>
		{/if}
		{@render secret('serial_number', m.items_f_serial(), false)}
		{#if duplicates.length > 0}
			<div class="warning" role="status">
				<p>{m.items_serial_duplicate()}</p>
				<ul>
					{#each duplicates as other (other.id)}
						<li>
							<a href={resolve('/items/[id]', { id: other.id })}>{other.label || other.model}</a>
						</li>
					{/each}
				</ul>
			</div>
		{/if}
		<div class="area">
			<label for="{id}-description">{optional(m.items_f_description())}</label>
			<textarea
				id="{id}-description"
				rows="3"
				maxlength={2000}
				aria-invalid={errors.description ? 'true' : undefined}
				bind:value={values.description}></textarea>
			{#if errors.description}<p class="error">{error('description')}</p>{/if}
		</div>
		<div class="row">
			<NumberInput
				label={m.items_f_quantity()}
				mode="numeric"
				decimals={0}
				bind:value={values.quantity}
				error={error('quantity')}
			/>
			<TextField
				label={optional(m.items_f_label())}
				bind:value={values.label}
				error={error('label')}
				hint={m.items_label_hint()}
				autocomplete="off"
				maxlength={30}
			/>
		</div>
		<ChoiceGroup
			label={m.items_f_condition()}
			options={conditionOptions}
			bind:value={values.condition}
		/>
		{#if shooting || borrowed}
			<ChoiceGroup
				label={m.items_f_ownership()}
				options={ownershipOptions}
				bind:value={values.ownership}
				error={error('ownership')}
			/>
		{/if}
		{#if borrowed}
			{@render secret('lender', m.items_f_lender(), false)}
		{/if}
		{#if shooting}
			<NumberInput
				label={m.items_f_rounds()}
				mode="numeric"
				decimals={0}
				unit={m.lists_rounds_unit()}
				bind:value={values.round_count_start}
				error={error('round_count_start')}
			/>
			<label class="check">
				<input
					type="checkbox"
					checked={values.history_unknown === 'yes'}
					onchange={(event) =>
						(values.history_unknown = event.currentTarget.checked ? 'yes' : 'no')}
				/>
				<span>{m.items_f_history_unknown()}</span>
			</label>
			<NumberInput
				label={optional(m.items_f_prep())}
				unit="CHF"
				decimals={2}
				bind:value={values.prep_rate}
				error={error('prep_rate_rappen')}
				hint={m.items_prep_hint()}
			/>
		{/if}
		{@render secret('notes', m.items_f_notes(), true)}
	</section>

	<section aria-labelledby="{id}-purchase">
		<h2 id="{id}-purchase">{borrowed ? m.items_part_borrowed() : m.items_part_purchase()}</h2>
		<TextField
			label={optional(borrowed ? m.items_f_borrowed_since() : m.items_f_purchase_date())}
			type="date"
			bind:value={values.purchase_date}
			error={error('purchase_date')}
		/>
		{#if !borrowed}
			<div class="pick">
				<Picker
					label={optional(m.items_f_vendor())}
					options={vendors}
					selected={values.vendor_id}
					onpick={(picked) => (values.vendor_id = picked)}
					oncreate={(name) => made('vendor_id', () => api.createVendor({ name, kind: 'shop' }))}
					error={error('vendor_id')}
				/>
				{@render clearable(m.items_f_vendor(), 'vendor_id')}
			</div>
			<div class="row">
				<NumberInput
					label={optional(m.items_f_list_price())}
					unit="CHF"
					decimals={2}
					bind:value={values.list_price}
					error={error('list_price_rappen')}
				/>
				<NumberInput
					label={optional(m.items_f_paid_price())}
					unit="CHF"
					decimals={2}
					bind:value={values.paid_price}
					error={error('paid_price_rappen')}
				/>
			</div>
			<TextField
				label={optional(m.items_f_url())}
				type="url"
				inputmode="url"
				bind:value={values.purchase_url}
				error={error('purchase_url')}
				autocomplete="off"
				maxlength={500}
			/>
			<TextField
				label={optional(m.items_f_article_no())}
				bind:value={values.article_no}
				error={error('article_no')}
				autocomplete="off"
				maxlength={100}
			/>
		{/if}
	</section>

	{#if conflict}
		<div class="warning" role="alert">
			<p>{m.items_conflict()}</p>
			<div class="actions">
				<Button variant="tinted" onclick={takeStored}>{m.items_conflict_load()}</Button>
				<Button variant="tinted" onclick={keepMine}>{m.items_conflict_keep()}</Button>
			</div>
		</div>
	{/if}
	{#if conflictKept}<p class="warning" role="status">{m.items_conflict_kept()}</p>{/if}
	{#if message}<p class="error" role="alert">{message}</p>{/if}

	<!-- One primary action, at the bottom of the screen on the phone (concept/flows.md 1). -->
	<div class="bar">
		<Button type="submit" value="save" disabled={busy}>{m.items_save()}</Button>
		{#if current === null}
			<Button type="submit" variant="tinted" value="next" disabled={busy}>
				{m.items_save_next()}
			</Button>
		{/if}
		<Button variant="plain" onclick={cancel}>{m.action_cancel()}</Button>
	</div>
</form>

<style>
	.item-form,
	section,
	.area {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.item-form {
		gap: var(--space-5);
	}
	.area {
		gap: var(--space-1);
		padding-block: var(--space-1);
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
	input[type='text'],
	textarea {
		width: 100%;
		min-height: var(--tap);
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--field-border);
		border-radius: var(--radius-control);
		background: var(--surface);
		color: var(--text);
		font: inherit;
		font-size: var(--input-size);
	}
	textarea {
		resize: vertical;
	}
	input[aria-invalid='true'],
	textarea[aria-invalid='true'] {
		border-color: var(--danger);
	}
	.pick {
		display: flex;
		align-items: flex-end;
		gap: var(--space-2);
	}
	.pick > :global(:first-child) {
		flex: 1;
	}
	.pick > :global(button) {
		margin-bottom: var(--space-1);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 0 var(--space-3);
	}
	.row > :global(*) {
		flex: 1 1 10rem;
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
	.check {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		min-height: var(--tap);
		color: var(--text);
		font-size: var(--text-body);
		cursor: pointer;
	}
	.check input {
		width: 1.375rem;
		height: 1.375rem;
		margin: 0;
		accent-color: var(--primary);
	}
	.warning {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-3);
		border-radius: var(--radius-control);
		background: var(--warn-bg);
		color: var(--warn);
	}
	.warning ul {
		margin: 0;
		padding-left: var(--space-5);
	}
	.warning a {
		display: inline-flex;
		align-items: center;
		min-height: var(--tap);
		color: var(--warn);
		font-weight: 600;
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
	.bar {
		position: sticky;
		bottom: 0;
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		margin-inline: calc(-1 * var(--space-4));
		padding: var(--space-3) var(--space-4) calc(var(--space-3) + var(--safe-bottom));
		border-top: 1px solid var(--border);
		background: var(--bg);
	}
	.bar > :global(*) {
		flex: 1 1 auto;
	}
</style>
