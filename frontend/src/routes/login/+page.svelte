<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, failureOf } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import { dropDrafts } from '#lib/draft.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { lastLogin } from '#lib/session.svelte.ts';
	import { Button, LanguageSwitch, Logo, TextField } from '#lib/ui/index.ts';

	let username = $state('');
	let password = $state('');
	let busy = $state(false);
	let message = $state('');

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		message = '';
		try {
			const me = await api.login({ username, password });
			password = '';
			// Another account's drafts never show up here.
			dropDrafts(me.id);
			// The password page needs the account: while the password must change, the server refuses GET /me.
			lastLogin.me = me;
			// The layout sends the account on: a new password first, then the wizard, else home.
			await goto(resolve('/'), { invalidateAll: true });
		} catch (error) {
			message = failureMessage(failureOf(error));
		} finally {
			busy = false;
		}
	}
</script>

<main class="page">
	<div class="brand"><Logo size={64} /></div>
	<h1 class="page-title">{m.login_title()}</h1>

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

	<LanguageSwitch />
</main>

<style>
	.brand {
		display: flex;
		justify-content: center;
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
