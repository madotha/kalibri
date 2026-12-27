<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, failureOf, fieldErrors, redirectFor } from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { dropDraft, readDraft, writeDraft } from '#lib/draft.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { lastLogin } from '#lib/session.svelte.ts';
	import { signOut } from '#lib/sign-out.ts';
	import { Button, Logo, TextField } from '#lib/ui/index.ts';

	// The forced change after the first sign-in (or a reset on the host), ported from Gefuel. Admins may pick another
	// username in the same step (first run: instead of "admin"). The account is known only right after the sign-in:
	// while the password must change, /me is refused.
	const account = lastLogin.me;
	const DRAFT = 'password';

	let current = $state('');
	let next = $state('');
	let repeat = $state('');
	// Only the username is kept as a draft; the passwords never leave this page.
	let username = $state(
		account ? (readDraft(account.id, DRAFT, { new_username: '' })?.new_username ?? '') : ''
	);
	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});

	const error = (field: string) => (errors[field] ? fieldMessage(field, errors[field]) : undefined);

	$effect(() => {
		if (account?.is_admin) writeDraft(account.id, DRAFT, { new_username: username });
	});

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		message = '';
		errors = {};
		if (next !== repeat) {
			errors = { repeat: 'mismatch' };
			return;
		}
		busy = true;
		try {
			await api.changePassword({
				current_password: current,
				new_password: next,
				new_username: username.trim() === '' ? null : username.trim()
			});
			current = next = repeat = '';
			if (account) dropDraft(account.id, DRAFT);
			lastLogin.me = null;
			// The layout sends an admin on to the wizard, everyone else home.
			await goto(resolve('/'), { invalidateAll: true });
		} catch (caught) {
			const failure = failureOf(caught);
			// Ten wrong current passwords end the session.
			if (redirectFor(failure) === '/login') {
				await goto(resolve('/login'), { invalidateAll: true });
				return;
			}
			errors = fieldErrors(failure);
			message = failureMessage(failure);
		} finally {
			busy = false;
		}
	}

	async function leave() {
		const failure = await signOut();
		message = failure ? failureMessage(failure) : '';
	}
</script>

<main class="page">
	<div class="brand"><Logo size={64} /></div>
	<h1 class="page-title">{m.password_title()}</h1>
	<p class="intro">{m.password_intro()}</p>

	<form onsubmit={submit}>
		<!-- Lets password managers store the new password under the right name. -->
		<input
			class="visually-hidden"
			type="text"
			name="username"
			autocomplete="username"
			value={account?.username ?? ''}
			readonly
			tabindex="-1"
			aria-hidden="true"
		/>
		<TextField
			label={m.password_current()}
			type="password"
			bind:value={current}
			autocomplete="current-password"
			error={error('current_password')}
			required
		/>
		<TextField
			label={m.password_new()}
			type="password"
			bind:value={next}
			autocomplete="new-password"
			minlength={12}
			maxlength={128}
			error={error('new_password')}
			required
		/>
		<TextField
			label={m.password_repeat()}
			type="password"
			bind:value={repeat}
			autocomplete="new-password"
			error={errors.repeat ? m.field_password_mismatch() : undefined}
			required
		/>
		{#if account?.is_admin}
			<TextField
				label={m.password_username()}
				bind:value={username}
				autocomplete="off"
				autocapitalize="none"
				spellcheck="false"
				maxlength={64}
				hint={m.password_username_hint({ username: account.username })}
				error={error('new_username')}
			/>
		{/if}

		{#if message}<p class="message" role="alert">{message}</p>{/if}

		<Button type="submit" size="large" disabled={busy}>{m.password_submit()}</Button>
		<Button variant="tinted" onclick={leave}>{m.sign_out()}</Button>
	</form>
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
