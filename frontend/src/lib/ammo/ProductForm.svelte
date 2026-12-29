<script lang="ts">
	import { onMount, tick, untrack } from 'svelte';
	import { api, fieldErrors, type AmmoType, type Lists } from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { FormDraft } from '#lib/draft.svelte.ts';
	import { decimalText, rappenOf, rappenText } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button, ChoiceGroup, NumberInput, Picker, TextField } from '#lib/ui/index.ts';
	import { failureHere } from './fail.ts';
	import { countOf } from './view.ts';

	interface Props {
		lists: Lists;
		/** The product to edit; null for a new one. */
		type: AmmoType | null;
		userId: string;
		/** Loads the lists again (after a picker made an entry). */
		reload: () => Promise<void>;
		onsaved: (saved: AmmoType) => void | Promise<void>;
		oncancel: () => void;
	}

	let { lists, type, userId, reload, onsaved, oncancel }: Props = $props();

	/**
	 * A product (Munitionssorte): Art, calibre, brand, description and rounds per box; the rest under "Weitere Angaben"
	 * (concept/flows.md 2, step 2a). Calibres and brands are made from their pickers.
	 */
	let current = $state(untrack(() => type));

	function valuesOf(from: AmmoType | null) {
		const ammo = lists.categories.filter((c) => c.scope === 'ammo' && !c.hidden);
		return {
			version: String(from?.version ?? 0),
			category_id: from?.category_id ?? (ammo.length === 1 ? ammo[0].id : ''),
			calibre_id: from?.calibre_id ?? '',
			manufacturer_id: from?.manufacturer_id ?? '',
			name: from?.name ?? '',
			rounds: from?.default_rounds == null ? '' : String(from.default_rounds),
			price: rappenText(from?.default_price_rappen),
			vendor_id: from?.default_vendor_id ?? '',
			weight:
				from?.bullet_weight_tenths_gr == null
					? ''
					: `${Math.trunc(from.bullet_weight_tenths_gr / 10)}.${from.bullet_weight_tenths_gr % 10}`,
			kind: from?.bullet_kind ?? '',
			article_no: from?.article_no ?? '',
			url: from?.url ?? '',
			reusable: from ? (from.reusable ? 'yes' : 'no') : '',
			hidden: from?.hidden ? 'yes' : 'no'
		};
	}

	const draft = new FormDraft(
		untrack(() => userId),
		untrack(() => `ammo.type.${type?.id ?? 'new'}`),
		untrack(() => valuesOf(type)),
		// A draft typed over an older version would undo what was saved since.
		(stored, initial) => stored.version === initial.version
	);
	const values = $derived(draft.values);

	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});
	let conflict = $state(false);
	let form = $state<HTMLFormElement>();

	onMount(() => {
		if (!current) form?.querySelector('input')?.focus();
	});

	const error = (field: string) => (errors[field] ? fieldMessage(field, errors[field]) : undefined);
	const optional = (label: string) => m.items_optional({ label });
	const visible = <T extends { id: string; name: string; hidden: boolean }>(
		entries: T[],
		keep: string
	) => entries.filter((e) => !e.hidden || e.id === keep).map((e) => ({ id: e.id, label: e.name }));
	const categories = $derived(
		visible(
			lists.categories.filter((c) => c.scope === 'ammo'),
			values.category_id
		)
	);
	const calibres = $derived(
		lists.calibres
			.filter((c) => !c.hidden || c.id === values.calibre_id)
			.map((c) => ({ id: c.id, label: c.name, aliases: c.aliases }))
	);
	const reusable = $derived(
		values.reusable === ''
			? (lists.categories.find((c) => c.id === values.category_id)?.reusable ?? false)
			: values.reusable === 'yes'
	);

	/** Makes a list entry from a picker; the lists are loaded again so that it shows. */
	async function made(field: string, make: () => Promise<{ id: string }>): Promise<string | null> {
		message = '';
		errors = {};
		try {
			const entry = await make();
			await reload();
			await tick();
			return entry.id;
		} catch (caught) {
			const failure = await failureHere(caught);
			if (!failure) return null;
			const rejected = fieldErrors(failure);
			if (rejected.name) errors = { [field]: rejected.name };
			message = failureMessage(failure);
			return null;
		}
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		const bad: Record<string, string> = {};
		for (const field of ['category_id', 'calibre_id', 'manufacturer_id'] as const) {
			if (!values[field]) bad[field] = 'required';
		}
		if (!values.name.trim()) bad.name = 'required';
		const rounds = values.rounds.trim() === '' ? null : countOf(values.rounds, 1);
		if (rounds === null && values.rounds.trim() !== '') bad.default_rounds = 'invalid';
		const price = values.price.trim() === '' ? null : rappenOf(values.price);
		if (price === null && values.price.trim() !== '') bad.default_price_rappen = 'invalid';
		let weight: number | null = null;
		if (values.weight.trim() !== '') {
			const parts = /^(\d{1,4})(?:\.(\d))?$/.exec(decimalText(values.weight) ?? '');
			weight = parts ? Number(parts[1] + (parts[2] ?? '0')) : null;
			if (!weight) bad.bullet_weight_tenths_gr = 'invalid';
		}
		errors = bad;
		message = '';
		if (Object.keys(bad).length > 0) {
			message = m.items_check_fields();
			return;
		}
		const text = (value: string) => value.trim() || null;
		const body = {
			category_id: values.category_id,
			calibre_id: values.calibre_id,
			manufacturer_id: values.manufacturer_id,
			name: values.name.trim(),
			default_rounds: rounds,
			default_price_rappen: price,
			default_vendor_id: values.vendor_id || null,
			bullet_weight_tenths_gr: weight,
			bullet_kind: text(values.kind),
			article_no: text(values.article_no),
			url: text(values.url),
			reusable: values.reusable === '' ? null : values.reusable === 'yes',
			hidden: values.hidden === 'yes'
		};
		busy = true;
		try {
			const saved = current
				? await api.updateAmmoType(current.id, { ...body, version: Number(values.version) })
				: await api.createAmmoType(body);
			draft.saved(valuesOf(current ? saved : null));
			conflict = false;
			await onsaved(saved);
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
		message = failureMessage(failure) || m.items_check_fields();
	}

	/** The version conflict: take the stored values, or keep the typed ones and save over it knowingly. */
	async function resolveConflict(keep: boolean) {
		if (!current) return;
		try {
			current = await api.ammoType(current.id);
			if (keep) values.version = String(current.version);
			else draft.saved(valuesOf(current));
			conflict = false;
		} catch (caught) {
			await fail(caught);
		}
	}

	function cancel() {
		draft.discard();
		oncancel();
	}
</script>

<form bind:this={form} onsubmit={submit} novalidate>
	<h2>{current ? m.ammo_product_edit() : m.ammo_product_new()}</h2>
	<Picker
		label={m.items_f_category()}
		options={categories}
		selected={values.category_id}
		onpick={(picked) => (values.category_id = picked)}
		error={error('category_id')}
	/>
	<Picker
		label={m.items_f_calibres()}
		options={calibres}
		selected={values.calibre_id}
		onpick={(picked) => (values.calibre_id = picked)}
		oncreate={(name) => made('calibre_id', () => api.createCalibre({ name }))}
		error={error('calibre_id')}
	/>
	<Picker
		label={m.ammo_f_brand()}
		options={visible(lists.manufacturers, values.manufacturer_id)}
		selected={values.manufacturer_id}
		onpick={(picked) => (values.manufacturer_id = picked)}
		oncreate={(name) => made('manufacturer_id', () => api.createManufacturer({ name }))}
		error={error('manufacturer_id')}
	/>
	<TextField
		label={m.items_f_description()}
		bind:value={values.name}
		error={error('name')}
		autocomplete="off"
		maxlength={100}
		required
	/>
	<NumberInput
		label={optional(m.ammo_f_rounds_per_box())}
		mode="numeric"
		decimals={0}
		bind:value={values.rounds}
		error={error('default_rounds')}
	/>
	<details open={current !== null}>
		<summary>{m.ammo_more()}</summary>
		<div class="stack">
			<div class="fields">
				<NumberInput
					label={optional(m.ammo_f_weight())}
					unit="gr"
					decimals={1}
					bind:value={values.weight}
					error={error('bullet_weight_tenths_gr')}
				/>
				<TextField
					label={optional(m.ammo_f_bullet_kind())}
					bind:value={values.kind}
					error={error('bullet_kind')}
					autocomplete="off"
					maxlength={50}
				/>
			</div>
			<NumberInput
				label={optional(m.ammo_f_price_per_box())}
				unit="CHF"
				decimals={2}
				bind:value={values.price}
				error={error('default_price_rappen')}
			/>
			<div class="pick">
				<Picker
					label={optional(m.items_f_vendor())}
					options={visible(lists.vendors, values.vendor_id)}
					selected={values.vendor_id}
					onpick={(picked) => (values.vendor_id = picked)}
					oncreate={(name) => made('vendor_id', () => api.createVendor({ name, kind: 'shop' }))}
				/>
				{#if values.vendor_id}
					<Button
						variant="tinted"
						aria-label={m.items_clear({ label: m.items_f_vendor() })}
						onclick={() => (values.vendor_id = '')}
					>
						<span aria-hidden="true">×</span>
					</Button>
				{/if}
			</div>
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
			<ChoiceGroup
				label={m.lists_reusable()}
				options={[
					{ value: 'yes', label: m.lists_reusable_yes() },
					{ value: 'no', label: m.lists_reusable_no() }
				]}
				bind:value={() => (reusable ? 'yes' : 'no'), (value) => (values.reusable = value)}
			/>
			{#if current}
				<ChoiceGroup
					label={m.lists_visibility()}
					options={[
						{ value: 'no', label: m.lists_visible() },
						{ value: 'yes', label: m.lists_hidden() }
					]}
					bind:value={values.hidden}
				/>
			{/if}
		</div>
	</details>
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
		<Button type="submit" disabled={busy}>{m.ammo_product_save()}</Button>
		<Button variant="plain" onclick={cancel}>{m.action_cancel()}</Button>
	</div>
</form>
