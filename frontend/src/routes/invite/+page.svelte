<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import {
		api,
		failureOf,
		fieldErrors,
		goToProvider,
		type InvitationPreview,
		type SignInOptions
	} from '#lib/api/client.ts';
	import { failureMessage, fieldMessage, oidcErrorMessage } from '#lib/api/messages.ts';
	import { dropDraft, dropDrafts, readDraft, writeDraft } from '#lib/draft.ts';
	import { tokenFromHash } from '#lib/invitations/token.ts';
	import { dayOf, formatDate } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { lastLogin } from '#lib/session.svelte.ts';
	import { Button, LanguageSwitch, Logo, TextField } from '#lib/ui/index.ts';

	let { data } = $props();

	/**
	 * The invitation page, ported from Gefuel without invitations to a vehicle. The token travels in the link's
	 * fragment (never sent to a server by the browser, never in a Referer); it is read once and taken out of the
	 * address bar and the history, only memory keeps it. The account is created with a password or through the
	 * identity provider; while only admins may use passwords (break-glass), only through the provider. The draft keeps
	 * username and display name on this device, never the password or the token.
	 */
	const DRAFT_USER = 'invite';
	const DRAFT = 'account';

	let token = '';
	let preview = $state<InvitationPreview | null>(null);
	let options = $state<SignInOptions | null>(null);
	let checking = $state(true);
	const draft = readDraft(DRAFT_USER, DRAFT, { username: '', display_name: '' });
	let username = $state(draft?.username ?? '');
	let displayName = $state(draft?.display_name ?? '');
	let password = $state('');
	let repeat = $state('');
	let busy = $state(false);
	// The provider sent the browser back without an account (the token is gone then).
	const oidcError = page.url.searchParams.get('oidc_error');
	let message = $state(oidcError ? oidcErrorMessage(oidcError) : '');
	let errors = $state<Record<string, string>>({});

	const sso = $derived(options?.oidc_enabled === true);
	const provider = $derived(options?.oidc_name ?? m.sso_generic_name());
	// Break-glass: only admins may use passwords, so a new account signs up through the provider.
	const withPassword = $derived(!(sso && options?.password_login === 'break_glass'));
	const error = (field: string) => (errors[field] ? fieldMessage(field, errors[field]) : undefined);

	$effect(() => {
		writeDraft(DRAFT_USER, DRAFT, { username, display_name: displayName });
	});

	onMount(async () => {
		token = tokenFromHash(window.location.hash) ?? '';
		if (window.location.hash || oidcError !== null) {
			// The browser's own call: SvelteKit's replaceState would keep the address with the token in the state of the
			// history entry. A reload does not repeat the provider's answer either.
			history.replaceState(history.state, '', resolve('/invite'));
		}
		try {
			options = await api.signInOptions();
		} catch {
			// The password form works without the options.
		}
		if (!token) {
			checking = false;
			if (!message) message = m.error_invitation_invalid();
			return;
		}
		try {
			preview = await api.checkInvitation(token);
		} catch (caught) {
			message = failureMessage(failureOf(caught));
		} finally {
			checking = false;
		}
	});

	function failed(caught: unknown) {
		const failure = failureOf(caught);
		errors = fieldErrors(failure);
		message = failureMessage(failure);
		// Used up or revoked meanwhile: nothing left to fill in.
		if (failure.kind === 'problem' && failure.code === 'invitation_invalid') {
			preview = null;
			token = '';
		}
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (!withPassword) {
			// Enter in a field while only the provider can sign people up.
			await signUpWithProvider();
			return;
		}
		message = '';
		errors = {};
		if (password !== repeat) {
			errors = { repeat: 'mismatch' };
			return;
		}
		busy = true;
		try {
			const me = await api.acceptInvitation({
				token,
				username,
				display_name: displayName.trim() || null,
				password
			});
			password = repeat = '';
			token = '';
			dropDraft(DRAFT_USER, DRAFT);
			// Another account's drafts never show up for the new one.
			dropDrafts(me.id);
			lastLogin.me = me;
			lastLogin.failedCodeAttempts = 0;
			lastLogin.recoveryCodesLeft = null;
			// The layout sends the new account on: the second factor first when the instance requires it.
			await goto(resolve('/'), { invalidateAll: true });
		} catch (caught) {
			password = repeat = '';
			failed(caught);
		} finally {
			busy = false;
		}
	}

	async function signUpWithProvider() {
		message = '';
		errors = {};
		busy = true;
		try {
			const redirect = await api.acceptInvitationWithProvider({
				token,
				username,
				display_name: displayName.trim() || null
			});
			password = repeat = '';
			// To the provider; the callback creates the account and signs it in. The draft stays until then: an error
			// brings the browser back here.
			goToProvider(redirect);
		} catch (caught) {
			failed(caught);
			busy = false;
		}
	}
</script>

<main class="page">
	<div class="brand"><Logo size={64} /></div>
	<h1 class="page-title">{m.invite_title()}</h1>

	{#if checking}
		<p class="intro" role="status">{m.invite_checking()}</p>
	{:else if preview}
		<p class="intro">
			{m.invite_intro({
				name: preview.invited_by,
				date: formatDate(dayOf(preview.expires_at))
			})}
		</p>
		{#if data.me}
			<p class="warning" role="status">{m.invite_signed_in({ username: data.me.username })}</p>
		{/if}

		<form onsubmit={submit}>
			<h2>{m.invite_account_section()}</h2>
			<TextField
				label={m.login_username()}
				bind:value={username}
				name="username"
				autocomplete="username"
				autocapitalize="none"
				spellcheck="false"
				enterkeyhint="next"
				maxlength={64}
				hint={m.invite_username_hint()}
				error={error('username')}
				required
			/>
			<TextField
				label={m.invite_display_name()}
				bind:value={displayName}
				name="display_name"
				autocomplete="name"
				enterkeyhint="next"
				maxlength={100}
				hint={sso ? m.invite_display_name_hint_sso({ provider }) : m.invite_display_name_hint()}
				error={error('display_name')}
			/>

			{#if sso}
				<!-- The provider comes right after the account details; the password is the other way. -->
				{#if message}<p class="message" role="alert">{message}</p>{/if}
				<Button size="large" onclick={signUpWithProvider} disabled={busy}>
					{m.invite_with_provider({ provider })}
				</Button>
				{#if withPassword}
					<p class="intro">{m.invite_or_password()}</p>
				{/if}
			{/if}

			{#if withPassword}
				<h2>{m.invite_password_section()}</h2>
				<TextField
					label={m.login_password()}
					type="password"
					bind:value={password}
					name="password"
					autocomplete="new-password"
					enterkeyhint="next"
					hint={m.invite_password_hint()}
					error={error('password')}
					required
				/>
				<TextField
					label={m.invite_password_repeat()}
					type="password"
					bind:value={repeat}
					name="password_repeat"
					autocomplete="new-password"
					enterkeyhint="go"
					error={error('repeat')}
					required
				/>
				{#if message && !sso}<p class="message" role="alert">{message}</p>{/if}
				<Button type="submit" size="large" variant={sso ? 'outline' : 'filled'} disabled={busy}>
					{m.invite_submit()}
				</Button>
			{/if}
		</form>
	{:else}
		{#if message}<p class="message" role="alert">{message}</p>{/if}
		<p class="intro">{m.invite_ask_again()}</p>
		<Button variant="tinted" href={resolve(data.me ? '/' : '/login')}>
			{data.me ? m.action_back() : m.login_title()}
		</Button>
	{/if}

	<LanguageSwitch />
</main>

<style>
	.brand {
		display: flex;
		justify-content: center;
	}
	.intro {
		margin-block: var(--space-2) var(--space-4);
		color: var(--muted);
	}
	h2 {
		margin-block-start: var(--space-3);
		font-size: var(--text-title);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.warning {
		padding: var(--space-3);
		border-radius: var(--radius-control);
		background: var(--warn-bg);
		color: var(--warn);
	}
	.message {
		margin: 0;
		color: var(--danger);
	}
</style>
