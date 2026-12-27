<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, failureOf, fieldErrors, redirectFor, type TotpSetup } from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { canCopy } from '#lib/secure-context.ts';
	import { withStepUp } from '#lib/step-up.svelte.ts';
	import { Button } from '#lib/ui/index.ts';
	import CodeField from './CodeField.svelte';
	import QrCode from './QrCode.svelte';
	import RecoveryCodeList from './RecoveryCodeList.svelte';
	import { groupKey } from './qr.ts';

	interface Props {
		/** The second factor is on and the user has seen the recovery codes. */
		ondone: () => void;
	}

	let { ondone }: Props = $props();

	/**
	 * Ported from Gefuel. scan: the key is shown, waiting for a code; codes: on, recovery codes shown once. The key and
	 * the codes live in this component only (no draft, no storage) and are dropped when it goes.
	 */
	let phase = $state<'loading' | 'scan' | 'codes' | 'failed'>('loading');
	let setup = $state<TotpSetup | null>(null);
	let codes = $state<string[]>([]);
	let code = $state('');
	let busy = $state(false);
	let message = $state('');
	let copied = $state('');
	let errors = $state<Record<string, string>>({});

	const error = (field: string) => (errors[field] ? fieldMessage(field, errors[field]) : undefined);

	async function fail(caught: unknown) {
		const failure = failureOf(caught);
		const target = redirectFor(failure);
		if (target) {
			await goto(resolve(target), { invalidateAll: true });
			return;
		}
		errors = fieldErrors(failure);
		message = failureMessage(failure);
	}

	async function start() {
		phase = 'loading';
		message = '';
		errors = {};
		try {
			setup = await withStepUp(() => api.totpSetup());
			phase = 'scan';
		} catch (caught) {
			phase = 'failed';
			await fail(caught);
		}
	}

	onMount(start);

	async function confirm(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		message = '';
		errors = {};
		const typed = code;
		code = '';
		try {
			const answer = await withStepUp(() => api.totpConfirm(typed));
			codes = answer.recovery_codes;
			setup = null;
			phase = 'codes';
		} catch (caught) {
			await fail(caught);
		} finally {
			busy = false;
		}
	}

	async function copySecret() {
		copied = '';
		try {
			await navigator.clipboard.writeText(setup?.secret ?? '');
			copied = m.totp_copied();
		} catch {
			// No clipboard (permission, old browser): the key is on screen to copy by hand.
		}
	}

	function done() {
		codes = [];
		ondone();
	}
</script>

{#if phase === 'loading'}
	<p class="intro" role="status">{m.setup_loading()}</p>
{:else if phase === 'scan' && setup}
	<p class="intro">{m.totp_scan_intro()}</p>
	<!-- otpauth: opens the authenticator app on this phone, not a page of this app. -->
	<Button variant="tinted" href={setup.otpauth_uri}>{m.totp_open_app()}</Button>
	<QrCode rows={setup.qr_rows} label={m.totp_qr_label()} />
	<p class="key-label">{m.totp_secret_label()}</p>
	<code class="secret">{groupKey(setup.secret)}</code>
	<!-- Without a clipboard (plain http:// at a private address) the key is copied by hand. -->
	{#if canCopy()}
		<div class="copy">
			<Button variant="tinted" onclick={copySecret}>{m.totp_copy_secret()}</Button>
			<span role="status">{copied}</span>
		</div>
	{/if}
	<form onsubmit={confirm}>
		<CodeField bind:value={code} allowRecovery={false} error={error('code')} />
		{#if message}<p class="message" role="alert">{message}</p>{/if}
		<Button type="submit" size="large" disabled={busy}>{m.totp_confirm()}</Button>
	</form>
{:else if phase === 'codes'}
	<p class="notice" role="status">{m.totp_enabled_notice()}</p>
	<RecoveryCodeList {codes} ondone={done} />
{:else}
	{#if message}<p class="message" role="alert">{message}</p>{/if}
	<Button onclick={start}>{m.action_retry()}</Button>
{/if}

<style>
	.intro {
		margin-block: var(--space-2) var(--space-4);
		color: var(--muted);
	}
	.key-label {
		margin-top: var(--space-4);
		font-size: var(--text-footnote);
		color: var(--muted);
	}
	.secret {
		display: block;
		font-size: var(--input-size);
		overflow-wrap: anywhere;
	}
	.copy {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		margin-block: var(--space-2) var(--space-4);
		font-size: var(--text-footnote);
		color: var(--muted);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.message {
		margin: 0;
		color: var(--danger);
	}
	.notice {
		padding: var(--space-3);
		border-radius: var(--radius-control);
		background: var(--ok-bg);
		color: var(--ok);
	}
</style>
