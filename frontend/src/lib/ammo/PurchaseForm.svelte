<script lang="ts">
	import { tick, untrack } from 'svelte';
	import { api, fieldErrors, type AmmoType, type Lists } from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { FormDraft } from '#lib/draft.svelte.ts';
	import { today } from '#lib/items/view.ts';
	import { formatCount, formatMoney, formatPerRound } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button, ChoiceGroup, NumberInput, Picker, Stepper, TextField } from '#lib/ui/index.ts';
	import { failureHere } from './fail.ts';
	import ProductForm from './ProductForm.svelte';
	import {
		BOXES_MAX,
		countOf,
		emptyLine,
		firstNumbers,
		LINES_MAX,
		numberRange,
		pricePreview,
		productOption,
		purchaseInput,
		readLines,
		withMode,
		withProduct,
		type LineValues,
		type PriceMode
	} from './view.ts';

	interface Props {
		lists: Lists;
		types: AmmoType[];
		userId: string;
		/** The vendor of the last purchase. */
		vendor: string;
		/** Started from a product's page. */
		product?: string;
		/** Loads the lists and products again; what is typed stays. */
		reload: () => Promise<void>;
		onsaved: (purchaseId: string) => Promise<void>;
		oncancel: () => void;
	}

	let { lists, types, userId, vendor, product = '', reload, onsaved, oncancel }: Props = $props();

	/** "Kauf erfassen" (concept/flows.md 2): N boxes per product, saved in one step. Kept as a draft on the device. */
	const start = () => ({
		date: today(),
		vendor_id: untrack(() => vendor),
		shipping: '',
		note: '',
		lines: JSON.stringify([emptyLine()])
	});
	const draft = new FormDraft(
		untrack(() => userId),
		'ammo.purchase',
		start()
	);
	const values = $derived(draft.values);
	const lines = $derived(readLines(values.lines));
	const firsts = $derived(firstNumbers(lines, types));

	const rows = $derived(
		lines.map((line, index) => ({
			line,
			type: types.find((t) => t.id === line.type),
			preview: pricePreview(line),
			first: firsts[index],
			count: countOf(line.boxes, 1, BOXES_MAX)
		}))
	);
	const boxTotal = $derived(rows.reduce((sum, row) => sum + (row.count ?? 0), 0));

	const setLines = (next: LineValues[]) => (values.lines = JSON.stringify(next));
	const change = (index: number, part: Partial<LineValues>) =>
		setLines(lines.map((line, i) => (i === index ? { ...line, ...part } : line)));

	function pick(index: number, type: AmmoType) {
		setLines(lines.map((line, i) => (i === index ? withProduct(line, type) : line)));
		errors = {};
	}

	untrack(() => {
		// From a product's page: it is the product of the first line that has none.
		const type = types.find((t) => t.id === product);
		const free = readLines(draft.values.lines).findIndex((line) => line.type === '');
		if (type && free >= 0) pick(free, type);
	});

	/** The line for which "Neues Produkt" is open. */
	let creating = $state<number | null>(null);
	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});

	const id = $props.id();
	const optional = (label: string) => m.items_optional({ label });
	/** The server names a line's field `lines[i].boxes`; the sentence is about the field. */
	const error = (field: string, code = errors[field]) =>
		code ? fieldMessage(field.replace(/^lines\[\d+\]\./, ''), code) : undefined;
	const at = (index: number, field: string) => error(`lines[${index}].${field}`);
	const options = $derived(types.filter((t) => !t.hidden).map((t) => productOption(t, lists)));
	const vendors = $derived(
		lists.vendors
			.filter((v) => !v.hidden || v.id === values.vendor_id)
			.map((v) => ({ id: v.id, label: v.name }))
	);

	async function createVendor(name: string): Promise<string | null> {
		message = '';
		try {
			const made = await api.createVendor({ name, kind: 'shop' });
			await reload();
			await tick();
			return made.id;
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure) message = failureMessage(failure) || m.field_list_name_invalid();
			return null;
		}
	}

	async function created(type: AmmoType) {
		const index = creating ?? 0;
		await reload();
		await tick();
		pick(index, type);
		creating = null;
		await tick();
		document.getElementById(`${id}-line-${index}`)?.focus();
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		const built = purchaseInput(values, lines);
		errors = built.errors;
		message = '';
		if (Object.keys(built.errors).length > 0) {
			message = error('lines') ?? m.items_check_fields();
			return;
		}
		busy = true;
		try {
			const saved = await api.createPurchase(built.input);
			draft.saved(start());
			await onsaved(saved.purchase.id);
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure) {
				errors = fieldErrors(failure);
				message = failureMessage(failure) || error('lines') || m.items_check_fields();
			}
		} finally {
			busy = false;
		}
	}

	function cancel() {
		draft.discard();
		oncancel();
	}

	const modes: { value: PriceMode; label: string }[] = [
		{ value: 'box', label: m.ammo_price_per_box() },
		{ value: 'round', label: m.ammo_price_per_round() },
		{ value: 'total', label: m.ammo_price_total() }
	];
</script>

{#if creating !== null}
	<ProductForm
		{lists}
		type={null}
		{userId}
		{reload}
		onsaved={created}
		oncancel={() => (creating = null)}
	/>
{:else}
	<form onsubmit={submit} novalidate>
		{#each rows as { line, type, preview, first, count }, index (index)}
			<section
				class="card"
				id="{id}-line-{index}"
				tabindex="-1"
				aria-label={m.ammo_line({ number: String(index + 1) })}
			>
				<Picker
					label={m.ammo_f_product()}
					{options}
					selected={line.type}
					onpick={(picked) => {
						const found = types.find((t) => t.id === picked);
						if (found) pick(index, found);
					}}
					error={at(index, 'ammo_type_id')}
				/>
				<Button variant="plain" onclick={() => (creating = index)}>
					{m.ammo_product_new()}
				</Button>
				{#if type && first !== null}
					<p class="muted">{m.ammo_next_number({ number: `#${first}` })}</p>
				{/if}
				<Stepper
					label={m.ammo_f_boxes()}
					min={1}
					max={BOXES_MAX}
					error={at(index, 'boxes')}
					bind:value={() => line.boxes, (value) => change(index, { boxes: value })}
				/>
				{#if first !== null && count !== null}
					<p role="status">{m.ammo_gets_numbers({ numbers: numberRange(first, count) })}</p>
				{/if}
				<Stepper
					label={m.ammo_f_rounds_per_box()}
					min={1}
					chips={[20, 25, 50]}
					error={at(index, 'rounds_per_box')}
					bind:value={() => line.rounds, (value) => change(index, { rounds: value })}
				/>
				<label class="check">
					<input
						type="checkbox"
						checked={line.unknown === 'yes'}
						onchange={(event) =>
							change(index, { unknown: event.currentTarget.checked ? 'yes' : 'no' })}
					/>
					<span>{m.ammo_price_unknown()}</span>
				</label>
				{#if line.unknown !== 'yes'}
					<ChoiceGroup
						label={m.ammo_price_mode()}
						options={modes}
						bind:value={
							() => line.mode,
							(value) =>
								setLines(lines.map((l, i) => (i === index ? withMode(l, value as PriceMode) : l)))
						}
					/>
					<NumberInput
						label={optional(m.items_disposal_price())}
						unit="CHF"
						decimals={line.mode === 'round' ? 3 : 2}
						error={at(index, 'price')}
						bind:value={() => line.price, (value) => change(index, { price: value })}
					/>
					{#if preview}
						<p class="muted">
							{m.ammo_price_preview({
								box:
									preview.boxMin === preview.boxMax
										? formatMoney(preview.boxMax)
										: `${formatMoney(preview.boxMin)} – ${formatMoney(preview.boxMax)}`,
								round: formatPerRound(preview.perRound),
								total: formatMoney(preview.total)
							})}
						</p>
					{/if}
				{/if}
				<details>
					<summary>{m.ammo_more()}</summary>
					<div class="stack">
						<TextField
							label={optional(m.ammo_f_lot())}
							error={at(index, 'lot_no')}
							autocomplete="off"
							maxlength={100}
							bind:value={() => line.lot, (value) => change(index, { lot: value })}
						/>
						<TextField
							label={optional(m.items_f_article_no())}
							error={at(index, 'article_no')}
							autocomplete="off"
							maxlength={100}
							bind:value={() => line.article, (value) => change(index, { article: value })}
						/>
						<TextField
							label={optional(m.items_f_url())}
							type="url"
							inputmode="url"
							error={at(index, 'url')}
							autocomplete="off"
							maxlength={500}
							bind:value={() => line.url, (value) => change(index, { url: value })}
						/>
						<TextField
							label={optional(m.ammo_f_box_note())}
							error={at(index, 'note')}
							autocomplete="off"
							maxlength={1000}
							bind:value={() => line.note, (value) => change(index, { note: value })}
						/>
					</div>
				</details>
				{#if lines.length > 1}
					<Button variant="plain" onclick={() => setLines(lines.filter((_, i) => i !== index))}>
						{m.ammo_line_remove({ number: String(index + 1) })}
					</Button>
				{/if}
			</section>
		{/each}
		{#if lines.length < LINES_MAX}
			<Button variant="tinted" onclick={() => setLines([...lines, emptyLine()])}>
				{m.ammo_line_add()}
			</Button>
		{/if}

		<section aria-label={m.items_part_purchase()}>
			<h2>{m.items_part_purchase()}</h2>
			<TextField
				label={m.items_disposal_date()}
				type="date"
				bind:value={values.date}
				error={error('date')}
			/>
			<div class="pick">
				<Picker
					label={optional(m.items_f_vendor())}
					options={vendors}
					selected={values.vendor_id}
					onpick={(picked) => (values.vendor_id = picked)}
					oncreate={createVendor}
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
			<NumberInput
				label={optional(m.ammo_f_shipping())}
				unit="CHF"
				decimals={2}
				bind:value={values.shipping}
				error={error('shipping_rappen')}
			/>
			<div class="area">
				<label for="{id}-note">{optional(m.items_disposal_remark())}</label>
				<textarea id="{id}-note" rows="2" maxlength={1000} bind:value={values.note}></textarea>
			</div>
		</section>

		{#if message}<p class="error" role="alert">{message}</p>{/if}
		<div class="bar">
			<Button type="submit" disabled={busy}>
				{boxTotal > 1 ? m.ammo_save_boxes({ count: formatCount(boxTotal) }) : m.items_save()}
			</Button>
			<Button variant="plain" onclick={cancel}>{m.action_cancel()}</Button>
		</div>
	</form>
{/if}
