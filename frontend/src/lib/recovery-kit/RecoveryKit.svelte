<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import {
		api,
		failureOf,
		redirectFor,
		type RecoveryKit,
		type RecoveryKitStatus
	} from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import { dayOf, formatDate } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { withStepUp } from '#lib/step-up.svelte.ts';
	import { Button } from '#lib/ui/index.ts';
	import { DELETE_COMMAND, RECOVER_COMMAND, kitFileName, kitText } from './kit-file.ts';

	interface Props {
		/** In the first-run wizard: `ondone` follows the confirmation (or an existing confirmed kit). */
		wizard?: boolean;
		ondone?: () => void;
	}

	let { wizard = false, ondone }: Props = $props();

	/**
	 * The recovery kit (concept/security-and-privacy.md 3.3), for admins: the state, making a kit (step-up), showing it
	 * once with download and print, the request to delete secrets/backup_identity, and the confirmation that it is
	 * stored away from the server. The kit lives in this component's memory only (no draft, no storage) and is dropped
	 * on confirmation or when the component goes.
	 */
	let status = $state<RecoveryKitStatus | null>(null);
	let kit = $state<RecoveryKit | null>(null);
	let stored = $state(false);
	let busy = $state(false);
	let message = $state('');
	let notice = $state('');

	async function fail(caught: unknown) {
		const failure = failureOf(caught);
		const target = redirectFor(failure);
		if (target) {
			await goto(resolve(target), { invalidateAll: true });
			return;
		}
		// A cancelled step-up says nothing new.
		message = failure.kind === 'step_up_required' ? '' : failureMessage(failure);
	}

	/** Never touches a kit on screen or the tick next to it. */
	async function load() {
		try {
			status = await api.recoveryKitStatus();
		} catch (caught) {
			await fail(caught);
		}
	}

	onPullRefresh(load);
	onMount(load);

	async function act(action: () => Promise<void>) {
		busy = true;
		message = '';
		notice = '';
		try {
			await action();
		} catch (caught) {
			await fail(caught);
		} finally {
			busy = false;
		}
	}

	const create = () =>
		act(async () => {
			kit = await withStepUp(() => api.createRecoveryKit());
			stored = false;
			await load();
		});

	const confirm = () =>
		act(async () => {
			status = await api.confirmRecoveryKit();
			kit = null;
			stored = false;
			notice = m.recovery_kit_confirmed_notice();
			ondone?.();
		});

	function download() {
		if (!kit) return;
		const url = URL.createObjectURL(new Blob([kitText(kit)], { type: 'text/plain;charset=utf-8' }));
		const link = document.createElement('a');
		link.href = url;
		link.download = kitFileName(kit);
		document.body.append(link);
		link.click();
		link.remove();
		// Some browsers read the file only after the click has returned.
		setTimeout(() => URL.revokeObjectURL(url), 10_000);
	}

	const day = (timestamp: string) => formatDate(dayOf(timestamp));
</script>

<p class="intro">{m.recovery_kit_intro()}</p>
<p class="intro">{m.recovery_kit_loss()}</p>

{#if status && !status.data_key_available}
	<p class="warning" role="alert">
		{m.recovery_kit_data_key_unavailable({
			command: RECOVER_COMMAND.replace('{file}', 'recovery-kit-kalibri-….txt')
		})}
	</p>
{:else if kit}
	<p class="notice" role="status">{m.recovery_kit_shown_once()}</p>
	<div class="sheet card">
		<p class="sheet-title">{m.recovery_kit_file_title()}</p>
		<p>{m.recovery_kit_file_instance({ name: kit.instance_name, url: kit.public_url })}</p>
		<p>{m.recovery_kit_file_created({ date: day(kit.created_at) })}</p>
		<h3>{m.recovery_kit_code_label()}</h3>
		<code class="code">{kit.recovery_code}</code>
		<h3>{m.recovery_kit_backup_label()}</h3>
		{#if kit.backup_identity}
			<p>{m.recovery_kit_backups()}</p>
			<pre><code>{kit.backup_identity}</code></pre>
		{:else}
			<p>{m.recovery_kit_no_backup_key()}</p>
		{/if}
	</div>
	<div class="actions">
		<Button variant="tinted" onclick={download}>{m.recovery_kit_download()}</Button>
		<Button variant="tinted" onclick={() => window.print()}>{m.recovery_kit_print()}</Button>
	</div>
	{#if kit.backup_identity}
		<p class="warning">{m.recovery_kit_delete_file({ command: DELETE_COMMAND })}</p>
	{/if}
	<label class="stored">
		<input type="checkbox" bind:checked={stored} />
		<span>{m.recovery_kit_stored()}</span>
	</label>
	<Button size="large" onclick={confirm} disabled={!stored || busy}>
		{m.recovery_kit_confirm()}
	</Button>
{:else if status}
	{#if status.backup_identity_on_server}
		<p class="warning">{m.recovery_kit_backup_on_server()}</p>
	{/if}
	<dl class="card">
		{#if status.created_at}
			<div><dt>{m.recovery_kit_status_made({ date: day(status.created_at) })}</dt></div>
			<div>
				<dt>
					{status.confirmed_at
						? m.recovery_kit_status_confirmed({ date: day(status.confirmed_at) })
						: m.recovery_kit_status_unconfirmed()}
				</dt>
			</div>
		{:else}
			<div><dt>{m.recovery_kit_status_none()}</dt></div>
		{/if}
	</dl>
	{#if status.created_at}
		<p class="intro">{m.recovery_kit_renew_warning()}</p>
	{/if}
	<div class="actions">
		<Button
			variant={wizard && status.confirmed_at ? 'tinted' : 'filled'}
			onclick={create}
			disabled={busy}
		>
			{status.created_at ? m.recovery_kit_renew() : m.recovery_kit_create()}
		</Button>
		{#if wizard && status.confirmed_at}
			<Button onclick={() => ondone?.()}>{m.action_continue()}</Button>
		{/if}
	</div>
{:else if !message}
	<p class="intro" role="status">{m.setup_loading()}</p>
{/if}

{#if notice}<p class="notice" role="status">{notice}</p>{/if}
{#if message}<p class="message" role="alert">{message}</p>{/if}

<style>
	.intro {
		margin-block: var(--space-2);
		color: var(--muted);
	}
	.sheet {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin-block: var(--space-3);
	}
	.sheet p {
		margin: 0;
	}
	.sheet-title {
		font-weight: 600;
	}
	h3 {
		margin: var(--space-3) 0 0;
		font-size: var(--text-body);
	}
	.code {
		display: block;
		font-size: var(--input-size);
		overflow-wrap: anywhere;
	}
	pre {
		margin: 0;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		font-size: var(--text-footnote);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		margin-block: var(--space-3);
	}
	.stored {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		min-height: var(--tap);
		margin-block: var(--space-3);
	}
	.stored input {
		flex: none;
		width: 1.5rem;
		height: 1.5rem;
		accent-color: var(--primary);
	}
	dl {
		margin: 0;
	}
	dl div {
		padding-block: var(--space-1);
	}
	dt {
		color: var(--muted);
	}
	.warning {
		padding: var(--space-3);
		border-radius: var(--radius-control);
		background: var(--warn-bg);
		color: var(--warn);
		overflow-wrap: anywhere;
	}
	.notice {
		padding: var(--space-3);
		border-radius: var(--radius-control);
		background: var(--ok-bg);
		color: var(--ok);
	}
	.message {
		margin-top: var(--space-3);
		color: var(--danger);
	}
	/* Printing gives the sheet alone, on white paper. */
	@media print {
		:global(body *) {
			visibility: hidden;
		}
		.sheet,
		.sheet :global(*) {
			visibility: visible;
		}
		.sheet {
			position: absolute;
			inset: 0 auto auto 0;
			box-shadow: none;
		}
	}
</style>
