<script lang="ts">
	import { failureMessage } from '#lib/api/messages.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { signOut } from '#lib/sign-out.ts';
	import { Button, LanguageSwitch, Logo } from '#lib/ui/index.ts';

	let { data } = $props();

	let message = $state('');
	const loadFailure = $derived(data.failure ? failureMessage(data.failure) : '');

	async function leave() {
		const failure = await signOut();
		message = failure ? failureMessage(failure) : '';
	}
</script>

<main class="page">
	<div class="start">
		<Logo size={96} />
		<h1 class="page-title">{m.app_name()}</h1>
		<p>{m.home_intro()}</p>
		{#if data.me}
			<p>{m.home_signed_in({ name: data.me.display_name })}</p>
			<Button variant="tinted" onclick={leave}>{m.sign_out()}</Button>
		{/if}
		{#if message || loadFailure}<p class="message" role="alert">{message || loadFailure}</p>{/if}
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
