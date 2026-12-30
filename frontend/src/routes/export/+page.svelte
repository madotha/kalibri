<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, failureOf, redirectFor, type Download, type TableFormat } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { withStepUp } from '#lib/step-up.svelte.ts';
	import { Button, ChoiceGroup } from '#lib/ui/index.ts';

	/**
	 * Mehr → Export (concept/flows.md 7): the inventory as files. The page says what each file holds before it is
	 * made; "ohne sensible Felder" is chosen first. Every export asks for a step-up when the last full sign-in is older
	 * than 10 minutes, and is audited. The file comes from the server as an answer that is never cached and goes
	 * straight to the browser's download; the page keeps nothing. The choices are no data and need no draft; the page
	 * loads nothing of its own, so it has nothing to refresh.
	 */
	let sensitive = $state('without');
	let format = $state<string>('xlsx');
	let busy = $state(false);
	let message = $state('');
	let notice = $state('');

	const withSensitive = $derived(sensitive === 'with');
	const tableFormat = $derived<TableFormat>(format === 'csv' ? 'csv' : 'xlsx');

	function save(file: Download) {
		const url = URL.createObjectURL(file.blob);
		const link = document.createElement('a');
		link.href = url;
		link.download = file.fileName;
		document.body.append(link);
		link.click();
		link.remove();
		// Some browsers read the file only after the click has returned.
		setTimeout(() => URL.revokeObjectURL(url), 10_000);
	}

	async function run(make: () => Promise<Download>) {
		busy = true;
		message = '';
		notice = '';
		try {
			const file = await withStepUp(make);
			save(file);
			notice = m.export_done({ name: file.fileName });
		} catch (caught) {
			const failure = failureOf(caught);
			const target = redirectFor(failure);
			if (target) {
				await goto(resolve(target), { invalidateAll: true });
				return;
			}
			if (failure.kind === 'step_up_required') message = '';
			else if (failure.kind === 'problem' && failure.code === 'data_key_unavailable')
				message = m.export_key_closed();
			else message = failureMessage(failure);
		} finally {
			busy = false;
		}
	}

	const items = () => run(() => api.exportItems({ format: tableFormat, sensitive: withSensitive }));
	const boxes = () => run(() => api.exportAmmoBoxes({ format: tableFormat }));
	const movements = () => run(() => api.exportMovements({ format: tableFormat }));
	const sessions = () =>
		run(() => api.exportSessions({ format: tableFormat, sensitive: withSensitive }));
	const all = () => run(() => api.exportAll({ sensitive: withSensitive }));
</script>

<main class="page">
	<p><a href={resolve('/')}>{m.action_back()}</a></p>
	<h1 class="page-title">{m.export_title()}</h1>
	<p class="intro">{m.export_intro()}</p>

	<ChoiceGroup
		label={m.export_sensitive_label()}
		options={[
			{ value: 'without', label: m.export_without_sensitive() },
			{ value: 'with', label: m.export_with_sensitive() }
		]}
		bind:value={sensitive}
		hint={m.export_sensitive_hint()}
	/>
	{#if withSensitive}
		<p class="warning" role="status">{m.export_sensitive_warning()}</p>
	{/if}

	<ChoiceGroup
		label={m.export_format_label()}
		options={[
			{ value: 'xlsx', label: m.export_format_xlsx() },
			{ value: 'csv', label: m.export_format_csv() }
		]}
		bind:value={format}
	/>

	<ul class="files">
		<li>
			<h2>{m.export_items_title()}</h2>
			<p>{withSensitive ? m.export_items_with() : m.export_items_without()}</p>
			<Button onclick={items} disabled={busy}>{m.export_items_button()}</Button>
		</li>
		<li>
			<h2>{m.export_boxes_title()}</h2>
			<p>{m.export_boxes_text()}</p>
			<Button variant="tinted" onclick={boxes} disabled={busy}>{m.export_boxes_button()}</Button>
		</li>
		<li>
			<h2>{m.export_movements_title()}</h2>
			<p>{m.export_movements_text()}</p>
			<Button variant="tinted" onclick={movements} disabled={busy}>
				{m.export_movements_button()}
			</Button>
		</li>
		<li>
			<h2>{m.export_sessions_title()}</h2>
			<p>{withSensitive ? m.export_sessions_with() : m.export_sessions_without()}</p>
			<Button variant="tinted" onclick={sessions} disabled={busy}>
				{m.export_sessions_button()}
			</Button>
		</li>
		<li>
			<h2>{m.export_all_title()}</h2>
			<p>{withSensitive ? m.export_all_with() : m.export_all_without()}</p>
			<Button variant="tinted" onclick={all} disabled={busy}>{m.export_all_button()}</Button>
		</li>
	</ul>

	{#if busy}<p class="intro" role="status">{m.export_busy()}</p>{/if}
	{#if notice}<p class="notice" role="status">{notice}</p>{/if}
	{#if message}<p class="message" role="alert">{message}</p>{/if}
</main>

<style>
	a {
		display: inline-flex;
		align-items: center;
		min-height: var(--tap);
		color: var(--primary);
	}
	.intro {
		color: var(--muted);
		margin-bottom: var(--space-4);
	}
	.files {
		display: flex;
		flex-direction: column;
		gap: var(--space-5);
		margin: var(--space-5) 0 0;
		padding: 0;
		list-style: none;
	}
	.files li {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: var(--space-2);
	}
	h2 {
		font-size: var(--text-title);
	}
	.files p {
		color: var(--muted);
	}
	.warning {
		padding: var(--space-3);
		border-radius: var(--radius-control);
		background: var(--warn-bg);
		color: var(--warn);
	}
	.notice {
		margin-top: var(--space-4);
		color: var(--ok);
	}
	.message {
		margin-top: var(--space-4);
		color: var(--danger);
	}
</style>
