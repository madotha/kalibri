<script lang="ts">
	import { onMount } from 'svelte';
	import { goto, invalidateAll, replaceState } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import {
		api,
		failureOf,
		goToProvider,
		redirectFor,
		type InstanceSettings,
		type SingleSignOn,
		type TotpStatus
	} from '#lib/api/client.ts';
	import { failureMessage, oidcErrorMessage } from '#lib/api/messages.ts';
	import { dayOf, formatDate } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import RecoveryKit from '#lib/recovery-kit/RecoveryKit.svelte';
	import AuditLog from '#lib/security/AuditLog.svelte';
	import SignedInDevices from '#lib/security/SignedInDevices.svelte';
	import { withStepUp } from '#lib/step-up.svelte.ts';
	import RecoveryCodeList from '#lib/totp/RecoveryCodeList.svelte';
	import TotpEnrol from '#lib/totp/TotpEnrol.svelte';
	import { Button, ChoiceGroup } from '#lib/ui/index.ts';

	let { data } = $props();

	/**
	 * Übersicht → Sicherheit: the second factor (set up, new recovery codes, switch off), single sign-on (connect,
	 * disconnect) when the server has a provider, the signed-in devices (sign out one or all others), the own audit log,
	 * and, for admins, the log of the instance, the instance settings "second factor required" and
	 * who may use the password form, and the recovery kit of the instance (made again after a step-up). Every change asks for a step-up when the last full sign-in is older than 10
	 * minutes. Recovery codes are shown once and kept in memory only. The provider sends the browser back here with
	 * `?oidc=linked|step_up` or `?oidc_error=<code>`.
	 */
	let sso = $state<SingleSignOn | null>(null);
	let confirmUnlink = $state<string | null>(null);
	let passwordLogin = $state('all');
	// Users who would be locked out by break-glass, after the server asked (409 users_without_single_sign_on).
	let affectedUsers = $state<number | null>(null);
	let status = $state<TotpStatus | null>(null);
	let settings = $state<InstanceSettings | null>(null);
	let phase = $state<'status' | 'enrol' | 'codes' | 'confirm-disable'>('status');
	let codes = $state<string[]>([]);
	let required = $state('on');
	let busy = $state(false);
	let message = $state('');
	let notice = $state('');

	const provider = $derived(sso?.provider_name ?? m.sso_generic_name());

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

	const onOff = (value: boolean) => (value ? 'on' : 'off');

	async function load() {
		try {
			status = await api.totpStatus();
			sso = await api.oidcStatus();
			if (data.me?.is_admin) {
				const fresh = await api.instanceSettings();
				// A choice that is not saved yet stays (pull to refresh).
				if (!settings || required === onOff(settings.require_second_factor))
					required = onOff(fresh.require_second_factor);
				if (!settings || passwordLogin === settings.password_login)
					passwordLogin = fresh.password_login;
				settings = fresh;
			}
		} catch (caught) {
			await fail(caught);
		}
	}

	onPullRefresh(() => {
		message = '';
		return load();
	});

	onMount(async () => {
		const params = page.url.searchParams;
		const back = params.get('oidc');
		const refused = params.get('oidc_error');
		if (back !== null || refused !== null) {
			// Shown once: a reload does not repeat it.
			replaceState(resolve('/security'), {});
		}
		await load();
		if (back === 'linked') notice = m.sso_linked_notice({ provider });
		else if (back === 'step_up') notice = m.sso_reauthenticated_notice();
		if (refused !== null) message = oidcErrorMessage(refused);
	});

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

	const connect = () =>
		act(async () => {
			goToProvider(await withStepUp(() => api.oidcLink('security')));
		});

	const disconnect = (id: string) =>
		act(async () => {
			await withStepUp(() => api.oidcUnlink(id));
			confirmUnlink = null;
			notice = m.sso_unlinked_notice({ provider });
			await load();
		});

	const savePasswordLogin = (confirm = false) =>
		act(async () => {
			const mode = passwordLogin === 'break_glass' ? 'break_glass' : 'all';
			try {
				settings = await withStepUp(() => api.setPasswordLogin(mode, confirm));
			} catch (caught) {
				const failure = failureOf(caught);
				if (failure.kind === 'problem' && failure.code === 'users_without_single_sign_on') {
					affectedUsers = failure.affectedUsers ?? 0;
					return;
				}
				throw caught;
			}
			affectedUsers = null;
			passwordLogin = settings.password_login;
			notice = m.security_saved();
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

	{#if sso?.enabled && phase === 'status'}
		<section aria-labelledby="sso-title">
			<h2 id="sso-title">{m.sso_section()}</h2>
			<p class="intro">{m.sso_intro({ provider })}</p>
			{#if sso.identities.length === 0}
				<p>{m.sso_not_connected()}</p>
				<Button onclick={connect} disabled={busy}>{m.sso_connect({ provider })}</Button>
			{:else}
				<ul class="card identities">
					{#each sso.identities as identity (identity.id)}
						<li>
							<span>
								{identity.display_label
									? m.sso_connected_as({
											label: identity.display_label,
											date: formatDate(dayOf(identity.linked_at))
										})
									: m.sso_connected_since({ date: formatDate(dayOf(identity.linked_at)) })}
							</span>
							{#if confirmUnlink === identity.id}
								<p class="warning" role="alert">{m.sso_disconnect_warning({ provider })}</p>
								<div class="actions">
									<Button variant="tinted" onclick={() => (confirmUnlink = null)}>
										{m.action_cancel()}
									</Button>
									<Button variant="danger" onclick={() => disconnect(identity.id)} disabled={busy}>
										{m.sso_disconnect_submit({ provider })}
									</Button>
								</div>
							{:else}
								<Button variant="tinted" onclick={() => (confirmUnlink = identity.id)}>
									{m.sso_disconnect()}
								</Button>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}
		</section>
	{/if}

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
			{#if settings.oidc_enabled}
				<ChoiceGroup
					label={m.password_login_label()}
					options={[
						{ value: 'all', label: m.password_login_all() },
						{ value: 'break_glass', label: m.password_login_break_glass() }
					]}
					bind:value={passwordLogin}
					hint={m.password_login_hint({ provider: settings.oidc_name ?? m.sso_generic_name() })}
				/>
				{#if affectedUsers !== null}
					<p class="warning" role="alert">
						{m.password_login_confirm_text({
							count: affectedUsers,
							provider: settings.oidc_name ?? m.sso_generic_name()
						})}
					</p>
					<div class="actions">
						<Button variant="tinted" onclick={() => (affectedUsers = null)}>
							{m.action_cancel()}
						</Button>
						<Button variant="danger" onclick={() => savePasswordLogin(true)} disabled={busy}>
							{m.password_login_confirm()}
						</Button>
					</div>
				{:else}
					<Button onclick={() => savePasswordLogin()} disabled={busy}>{m.security_save()}</Button>
				{/if}
			{/if}
		</section>
	{/if}

	{#if data.me?.is_admin && phase === 'status'}
		<section aria-labelledby="kit-title">
			<h2 id="kit-title">{m.recovery_kit_title()}</h2>
			<RecoveryKit />
		</section>
	{/if}

	{#if phase === 'status'}
		<section aria-labelledby="devices-title">
			<h2 id="devices-title">{m.security_devices_title()}</h2>
			<SignedInDevices />
		</section>

		<section aria-labelledby="log-title">
			<h2 id="log-title">{m.security_log_title()}</h2>
			<p class="intro">{m.security_log_intro()}</p>
			<AuditLog scope="own" />
		</section>
	{/if}

	{#if data.me?.is_admin && phase === 'status'}
		<section aria-labelledby="instance-log-title">
			<h2 id="instance-log-title">{m.security_log_instance_title()}</h2>
			<p class="intro">{m.security_log_instance_intro()}</p>
			<AuditLog scope="instance" />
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
	.identities {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.identities li {
		display: flex;
		flex-direction: column;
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
