<script lang="ts">
	import { onDestroy, tick, untrack } from 'svelte';
	import { resolve } from '$app/paths';
	import Batches from '#lib/import/Batches.svelte';
	import ColumnsStep from '#lib/import/ColumnsStep.svelte';
	import Created from '#lib/import/Created.svelte';
	import ListsStep from '#lib/import/ListsStep.svelte';
	import MatchingStep from '#lib/import/MatchingStep.svelte';
	import PreviewStep from '#lib/import/PreviewStep.svelte';
	import ProductsStep from '#lib/import/ProductsStep.svelte';
	import SheetsStep from '#lib/import/SheetsStep.svelte';
	import Undo from '#lib/import/Undo.svelte';
	import { Wizard, type Step } from '#lib/import/wizard.svelte.ts';
	import '#lib/import/import.css';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { Button } from '#lib/ui/index.ts';

	let { data } = $props();

	/**
	 * Mehr → Import (concept/flows.md 6): a spreadsheet into the inventory, step by step. A desktop flow that works
	 * on a phone too. The server keeps the file for this session only; see wizard.svelte.ts for what the page keeps.
	 */
	const wizard = new Wizard(() => data.me?.id ?? '');
	/** The result was undone on the result step. */
	let resultUndone = $state(false);
	let heading = $state<HTMLHeadingElement>();

	const STEPS: Step[] = [
		'file',
		'sheets',
		'columns',
		'lists',
		'products',
		'matching',
		'preview',
		'result'
	];
	const title = (step: Step): string =>
		({
			file: m.imp_step_file,
			sheets: m.imp_step_sheets,
			columns: m.imp_step_columns,
			lists: m.imp_step_lists,
			products: m.imp_step_products,
			matching: m.imp_step_matching,
			preview: m.imp_step_preview,
			result: m.imp_step_result
		})[step]();

	// A new step starts at its heading, also for the keyboard and a screen reader.
	let last: Step = 'file';
	$effect(() => {
		const step = wizard.step;
		untrack(() => {
			if (step === last) return;
			last = step;
			void tick().then(() => heading?.focus());
		});
	});

	// Pulling down loads the entries to choose from again; the choices stay.
	onPullRefresh(() =>
		wizard.step === 'lists'
			? wizard.loadLists()
			: wizard.step === 'matching'
				? Promise.all([wizard.loadLists(), wizard.loadInventory()])
				: undefined
	);
	// Leaving the page: the server forgets the file (it holds serial numbers) now.
	onDestroy(() => wizard.discard());

	async function chosen(event: Event & { currentTarget: HTMLInputElement }) {
		const input = event.currentTarget;
		const file = input.files?.[0];
		// The same file can be chosen again after an error.
		if (file) {
			resultUndone = false;
			await wizard.upload(file);
		}
		input.value = '';
	}

	/** After the products: the weapons and ammunition of usage rows, when there are any. */
	async function afterProducts() {
		const preview = wizard.preview!;
		if (preview.weapons.length + preview.ammo.length > 0) {
			await wizard.loadInventory();
			wizard.step = 'matching';
		} else {
			wizard.step = 'preview';
		}
	}

	async function toLists() {
		wizard.remember();
		if (await wizard.refresh()) {
			await wizard.loadLists();
			wizard.step = 'lists';
		}
	}
</script>

<main class="page">
	<p><a href={resolve('/')}>{m.action_back()}</a></p>
	<h1 class="page-title">{m.imp_title()}</h1>

	<div class="imp-step">
		<h2 bind:this={heading} tabindex="-1">
			{m.imp_step({ number: STEPS.indexOf(wizard.step) + 1, total: STEPS.length })}:
			{title(wizard.step)}
		</h2>

		{#if wizard.step === 'file'}
			<p class="imp-muted">{m.imp_file_intro()}</p>
			{#if wizard.notice}<p class="imp-warn" role="alert">{wizard.notice}</p>{/if}
			<label class="file">
				<span>{m.imp_file_label()}</span>
				<input type="file" accept=".xlsx,.csv" onchange={chosen} disabled={wizard.busy} />
			</label>
		{:else if wizard.step === 'sheets'}
			<SheetsStep {wizard} />
		{:else if wizard.step === 'columns'}
			<ColumnsStep {wizard} onnext={toLists} />
		{:else if wizard.step === 'lists'}
			<ListsStep
				{wizard}
				onnext={() =>
					wizard.preview!.products.length > 0 ? (wizard.step = 'products') : afterProducts()}
			/>
		{:else if wizard.step === 'products'}
			<ProductsStep {wizard} onnext={afterProducts} />
		{:else if wizard.step === 'matching'}
			<MatchingStep {wizard} onnext={() => (wizard.step = 'preview')} />
		{:else if wizard.step === 'preview'}
			<PreviewStep {wizard} />
		{:else if wizard.batch}
			{#if resultUndone}
				<p class="imp-ok" role="status">{m.imp_undone({ name: wizard.batch.file_name })}</p>
			{:else}
				<p class="imp-ok" role="status">{m.imp_done({ name: wizard.batch.file_name })}</p>
				<Created batch={wizard.batch} />
				<Undo batch={wizard.batch} onundone={() => (resultUndone = true)} />
			{/if}
			<div class="imp-actions">
				<Button href={resolve('/items')}>{m.items_title()}</Button>
				<Button variant="tinted" href={resolve('/ammo')}>{m.ammo_title()}</Button>
				{#if wizard.batch.summary.created.range_sessions > 0}
					<Button variant="tinted" href={resolve('/sessions')}>{m.ses_title()}</Button>
				{/if}
				<Button variant="tinted" onclick={() => (wizard.step = 'file')}>{m.imp_another()}</Button>
			</div>
		{/if}

		{#if wizard.busy}<p class="imp-muted" role="status">{m.imp_busy_now()}</p>{/if}
		{#if wizard.message}<p class="imp-error" role="alert">{wizard.message}</p>{/if}
		{#if wizard.stale && !wizard.busy && wizard.preview && wizard.step !== 'columns'}
			<div class="imp-actions">
				<Button variant="tinted" onclick={() => wizard.refresh()}>{m.action_retry()}</Button>
			</div>
		{/if}
	</div>

	{#if wizard.step === 'file'}
		<div class="batches"><Batches /></div>
	{/if}
</main>

<style>
	a {
		display: inline-flex;
		align-items: center;
		min-height: var(--tap);
		color: var(--primary);
	}
	.file {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
	}
	.file span {
		font-size: var(--text-footnote);
		color: var(--muted);
	}
	.file input {
		width: 100%;
		min-height: var(--tap);
		padding: var(--space-2);
		border: 1px dashed var(--field-border);
		border-radius: var(--radius-control);
		background: var(--surface);
		color: var(--text);
		font-size: var(--input-size);
	}
	.batches {
		margin-top: var(--space-6);
	}
</style>
