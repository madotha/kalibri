<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, failureOf, type Me } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button, LanguageSwitch, Logo } from '#lib/ui/index.ts';

	let me = $state<Me | null>(null);
	let message = $state('');

	$effect(() => {
		api.me().then(
			(answer) => (me = answer),
			(error: unknown) => {
				const failure = failureOf(error);
				if (failure.kind === 'unauthorized') void goto(resolve('/login'));
				else message = failureMessage(failure);
			}
		);
	});

	async function signOut() {
		try {
			await api.logout();
		} catch (error) {
			// Without a session there is nothing to end; anything else is said.
			const failure = failureOf(error);
			if (failure.kind !== 'unauthorized') {
				message = failureMessage(failure);
				return;
			}
		}
		await goto(resolve('/login'));
	}
</script>

<main class="page">
	<div class="start">
		<Logo size={96} />
		<h1 class="page-title">{m.app_name()}</h1>
		<p>{m.home_intro()}</p>
		{#if me}
			<p>{m.home_signed_in({ name: me.display_name })}</p>
			<Button variant="tinted" onclick={signOut}>{m.sign_out()}</Button>
		{/if}
		{#if message}<p class="message" role="alert">{message}</p>{/if}
	</div>
	<LanguageSwitch />
</main>

<style>
	.start {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-3);
		text-align: center;
	}
	p {
		color: var(--muted);
	}
	.message {
		color: var(--danger);
	}
</style>
