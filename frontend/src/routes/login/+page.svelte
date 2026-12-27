<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, failureOf, fieldErrors, needsSecondFactor, type Me } from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { dropDrafts } from '#lib/draft.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { lastLogin } from '#lib/session.svelte.ts';
	import CodeField from '#lib/totp/CodeField.svelte';
	import { Button, LanguageSwitch, Logo, TextField } from '#lib/ui/index.ts';

	// password: username and password; code: the password was right and the account has a second factor.
	let step = $state<'password' | 'code'>('password');
	let username = $state('');
	let password = $state('');
	let code = $state('');
	let recovery = $state(false);
	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});

	const error = (field: string) => (errors[field] ? fieldMessage(field, errors[field]) : undefined);

	async function signedIn(me: Me, failedCodeAttempts = 0, recoveryCodesLeft: number | null = null) {
		// Another account's drafts never show up here.
		dropDrafts(me.id);
		// The password page needs the account: while the password must change, the server refuses GET /me.
		lastLogin.me = me;
		lastLogin.failedCodeAttempts = failedCodeAttempts;
		lastLogin.recoveryCodesLeft = recoveryCodesLeft;
		// The layout sends the account on: a new password first, then the second factor and the wizard, else home.
		await goto(resolve('/'), { invalidateAll: true });
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		message = '';
		try {
			const answer = await api.login({ username, password });
			password = '';
			if (needsSecondFactor(answer)) {
				code = '';
				recovery = false;
				errors = {};
				step = 'code';
				return;
			}
			await signedIn(answer);
		} catch (caught) {
			message = failureMessage(failureOf(caught));
		} finally {
			busy = false;
		}
	}

	async function submitCode(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		message = '';
		errors = {};
		const typed = code;
		code = '';
		try {
			const { failed_code_attempts, recovery_codes_left, ...me } = await api.loginTotp(typed);
			await signedIn(me, failed_code_attempts, recovery_codes_left);
		} catch (caught) {
			const failure = failureOf(caught);
			if (failure.kind === 'unauthorized') {
				// The 5 minutes are over, the third code was wrong, or the second factor was reset meanwhile: start again
				// with the password.
				step = 'password';
				message =
					failure.code === 'unauthorized' ? m.login_code_expired() : failureMessage(failure);
				return;
			}
			errors = fieldErrors(failure);
			message = errors.code ? '' : failureMessage(failure);
		} finally {
			busy = false;
		}
	}

	function back() {
		step = 'password';
		code = '';
		message = '';
		errors = {};
		// Ends the waiting step on the server too; if that fails, it ends by itself after 5 minutes.
		void api.logout().catch(() => undefined);
	}
</script>

<main class="page">
	<div class="brand"><Logo size={64} /></div>
	<h1 class="page-title">{m.login_title()}</h1>

	{#if step === 'password'}
		<form onsubmit={submit}>
			<TextField
				label={m.login_username()}
				bind:value={username}
				name="username"
				autocomplete="username"
				autocapitalize="none"
				spellcheck="false"
				enterkeyhint="next"
				required
			/>
			<TextField
				label={m.login_password()}
				type="password"
				bind:value={password}
				name="password"
				autocomplete="current-password"
				enterkeyhint="go"
				required
			/>
			{#if message}<p class="message" role="alert">{message}</p>{/if}
			<Button type="submit" size="large" disabled={busy}>{m.login_submit()}</Button>
		</form>
	{:else}
		<p class="intro">{recovery ? m.login_recovery_intro() : m.login_code_intro()}</p>
		<form onsubmit={submitCode}>
			<CodeField bind:value={code} bind:recovery error={error('code')} />
			{#if message}<p class="message" role="alert">{message}</p>{/if}
			<Button type="submit" size="large" disabled={busy}>{m.login_code_submit()}</Button>
			<Button variant="plain" onclick={back}>{m.action_back()}</Button>
		</form>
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
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.message {
		margin: 0;
		color: var(--danger);
	}
</style>
