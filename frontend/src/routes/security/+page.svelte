<script lang="ts">
	import { onMount } from 'svelte';
	import { goto, invalidateAll } from '$app/navigation';
	import { resolve } from '$app/paths';
	import {
		api,
		failureOf,
		redirectFor,
		type InstanceSettings,
		type TotpStatus
	} from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { withStepUp } from '#lib/step-up.svelte.ts';
	import RecoveryCodeList from '#lib/totp/RecoveryCodeList.svelte';
	import TotpEnrol from '#lib/totp/TotpEnrol.svelte';
	import { Button, ChoiceGroup } from '#lib/ui/index.ts';

	let { data } = $props();

	/**
	 * Mehr → Sicherheit: the second factor (set up, new recovery codes, switch off) and, for admins, the instance
	 * setting "second factor required". Every change asks for a step-up when the last full sign-in is older than 10
	 * minutes. Recovery codes are shown once and kept in memory only.
	 */
	let status = $state<TotpStatus | null>(null);
	let settings = $state<InstanceSettings | null>(null);
	let phase = $state<'status' | 'enrol' | 'codes' | 'confirm-disable'>('status');
	let codes = $state<string[]>([]);
	let required = $state('on');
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

	async function load() {
		try {
			status = await api.totpStatus();
			if (data.me?.is_admin) {
				settings = await api.instanceSettings();
				required = settings.require_second_factor ? 'on' : 'off';
			}
		} catch (caught) {
			await fail(caught);
		}
	}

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

	const renew = () =>
		act(async () => {
			codes = (await withStepUp(() => api.renewRecoveryCodes())).recovery_codes;
			phase = 'codes';
		});

	const disable = () =>
		act(async () => {
			await withStepUp(() => api.totpDisable());
			phase = 'status';
			notice = m.totp_disabled_notice();
			// While the instance requires it, the layout sends the account to the set-up.
			await invalidateAll();
			await load();
		});

	const saveRequired = () =>
		act(async () => {
			settings = await withStepUp(() => api.setSecondFactorRequired(required === 'on'));
			required = settings.require_second_factor ? 'on' : 'off';
			notice = m.security_saved();
			await invalidateAll();
		});

	async function finished() {
		codes = [];
		phase = 'status';
		await invalidateAll();
		await load();
	}
</script>

<main class="page">
	<p><a href={resolve('/')}>{m.action_back()}</a></p>
	<h1 class="page-title">{m.security_title()}</h1>

	<section aria-labelledby="totp-title">
		<h2 id="totp-title">{m.second_factor_title()}</h2>
		{#if phase === 'enrol'}
			<TotpEnrol ondone={finished} />
		{:else if phase === 'codes'}
			<RecoveryCodeList {codes} ondone={finished} />
		{:else if status}
			<p class="intro">{m.totp_intro()}</p>
			<dl class="card">
				<div>
					<dt>{m.totp_status_label()}</dt>
					<dd>{status.enabled ? m.totp_status_on() : m.totp_status_off()}</dd>
				</div>
				{#if status.enabled}
					<div>
						<dt>{m.totp_codes_left_label()}</dt>
						<dd>{status.recovery_codes_left}</dd>
					</div>
				{/if}
			</dl>
			{#if !status.enabled}
				<Button onclick={() => (phase = 'enrol')}>{m.totp_setup_start()}</Button>
			{:else if phase === 'confirm-disable'}
				<p class="warning" role="alert">
					{status.required ? m.totp_disable_required_warning() : m.totp_disable_warning()}
				</p>
				<div class="actions">
					<Button variant="tinted" onclick={() => (phase = 'status')}>{m.action_cancel()}</Button>
					<Button variant="danger" onclick={disable} disabled={busy}>
						{m.totp_disable_submit()}
					</Button>
				</div>
			{:else}
				<div class="actions">
					<Button variant="tinted" onclick={renew} disabled={busy}>{m.totp_renew_start()}</Button>
					<Button variant="tinted" onclick={() => (phase = 'confirm-disable')}>
						{m.totp_disable_start()}
					</Button>
				</div>
			{/if}
		{:else if !message}
			<p class="intro" role="status">{m.setup_loading()}</p>
		{/if}
	</section>

	{#if settings && phase === 'status'}
		<section aria-labelledby="instance-title">
			<h2 id="instance-title">{m.security_instance_title()}</h2>
			<ChoiceGroup
				label={m.security_require_label()}
				options={[
					{ value: 'on', label: m.security_require_on() },
					{ value: 'off', label: m.security_require_off() }
				]}
				bind:value={required}
				hint={settings.second_factor_off_by_environment
					? m.security_require_env_off()
					: m.security_require_hint()}
			/>
			<Button onclick={saveRequired} disabled={busy}>{m.security_save()}</Button>
		</section>
	{/if}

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
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		margin-top: var(--space-5);
	}
	h2 {
		font-size: var(--text-title);
	}
	.intro {
		color: var(--muted);
	}
	dl {
		margin: 0;
	}
	dl div {
		display: flex;
		justify-content: space-between;
		gap: var(--space-3);
		padding-block: var(--space-1);
	}
	dt {
		color: var(--muted);
	}
	dd {
		margin: 0;
		font-weight: 600;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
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
