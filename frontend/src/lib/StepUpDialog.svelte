<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, failureOf, fieldErrors, goToProvider, type SingleSignOn } from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { stepUp } from '#lib/step-up.svelte.ts';
	import CodeField from '#lib/totp/CodeField.svelte';
	import { Button, TextField } from '#lib/ui/index.ts';

	/**
	 * The dialog of `withStepUp`: password, and a code when the account has a second factor; or, when the account has
	 * a linked identity, a new sign-in at the identity provider (which leaves the app and comes back to the security
	 * page, the wizard or the administration, where the action is tried again). A native modal <dialog>: the keyboard
	 * stays inside, Escape cancels. Nothing typed here outlives the dialog.
	 */
	let dialog = $state<HTMLDialogElement>();
	let password = $state('');
	let code = $state('');
	let recovery = $state(false);
	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});

	// Loaded when the dialog opens; null until then (or when it failed): the password form alone.
	let sso = $state<SingleSignOn | null>(null);

	const withCode = $derived(page.data.me?.second_factor_enabled === true);
	const withProvider = $derived(sso !== null && sso.enabled && sso.identities.length > 0);
	const withPassword = $derived(sso === null || sso.has_password);
	const provider = $derived(sso?.provider_name ?? m.sso_generic_name());
	const error = (field: string) => (errors[field] ? fieldMessage(field, errors[field]) : undefined);

	function clear() {
		password = '';
		code = '';
		recovery = false;
		message = '';
		errors = {};
	}

	$effect(() => {
		if (!dialog) return;
		if (stepUp.pending && !dialog.open) {
			dialog.showModal();
			void loadSso();
		}
		if (!stepUp.pending && dialog.open) dialog.close();
	});

	async function loadSso() {
		try {
			sso = await api.oidcStatus();
		} catch {
			sso = null;
		}
	}

	async function confirmWithProvider() {
		busy = true;
		message = '';
		try {
			const path = page.url.pathname;
			const returnTo = path.startsWith('/setup')
				? 'setup'
				: path.startsWith('/admin')
					? 'admin'
					: 'security';
			goToProvider(await api.oidcStepUp(returnTo));
		} catch (caught) {
			message = failureMessage(failureOf(caught));
			busy = false;
		}
	}

	function finish(confirmed: boolean) {
		clear();
		stepUp.pending?.done(confirmed);
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		message = '';
		errors = {};
		try {
			await api.stepUp({ password, code: withCode ? code : null });
			finish(true);
		} catch (caught) {
			const failure = failureOf(caught);
			password = '';
			code = '';
			if (failure.kind === 'unauthorized') {
				finish(false);
				await goto(resolve('/login'), { invalidateAll: true });
				return;
			}
			errors = fieldErrors(failure);
			message = failureMessage(failure);
		} finally {
			busy = false;
		}
	}
</script>

<dialog bind:this={dialog} aria-labelledby="step-up-title" oncancel={() => finish(false)}>
	<form onsubmit={submit}>
		<h2 id="step-up-title">{m.step_up_title()}</h2>
		{#if withProvider}
			<p class="intro">{m.sso_reauth_intro_provider({ provider })}</p>
			<Button onclick={confirmWithProvider} disabled={busy}>
				{m.sso_reauth_with({ provider })}
			</Button>
		{/if}
		{#if withPassword}
			<p class="intro">
				{withProvider
					? m.sso_reauth_or_password()
					: withCode
						? m.step_up_intro_code()
						: m.step_up_intro()}
			</p>
			<TextField
				label={m.login_password()}
				type="password"
				bind:value={password}
				autocomplete="current-password"
				error={error('password')}
				required
			/>
			{#if withCode}
				<CodeField bind:value={code} bind:recovery error={error('code')} />
			{/if}
		{/if}
		{#if message}<p class="message" role="alert">{message}</p>{/if}
		<div class="actions">
			<Button variant="tinted" onclick={() => finish(false)}>{m.action_cancel()}</Button>
			{#if withPassword}
				<Button type="submit" disabled={busy}>{m.step_up_submit()}</Button>
			{/if}
		</div>
	</form>
</dialog>

<style>
	dialog {
		width: min(100% - 2 * var(--space-4), var(--content-max));
		padding: var(--space-5) var(--space-4);
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--surface);
		color: var(--text);
		box-shadow: var(--shadow);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	h2 {
		font-size: var(--text-title);
	}
	.intro {
		color: var(--muted);
	}
	.message {
		color: var(--danger);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: var(--space-2);
	}
</style>
