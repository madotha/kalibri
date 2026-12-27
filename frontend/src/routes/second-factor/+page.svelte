<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { failureMessage } from '#lib/api/messages.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { signOut } from '#lib/sign-out.ts';
	import TotpEnrol from '#lib/totp/TotpEnrol.svelte';
	import { Button, Logo } from '#lib/ui/index.ts';

	/**
	 * Forced set-up: the instance requires a second factor and this account has none. Until it is set up the server
	 * lets the session reach only this, the password change and sign-out.
	 */
	let message = $state('');

	async function done() {
		await goto(resolve('/'), { invalidateAll: true });
	}

	async function leave() {
		const failure = await signOut();
		message = failure ? failureMessage(failure) : '';
	}
</script>

<main class="page">
	<div class="brand"><Logo size={64} /></div>
	<h1 class="page-title">{m.second_factor_title()}</h1>
	<p class="intro">{m.second_factor_required_intro()}</p>
	<TotpEnrol ondone={done} />
	{#if message}<p class="message" role="alert">{message}</p>{/if}
	<div class="leave">
		<Button variant="plain" onclick={leave}>{m.sign_out()}</Button>
	</div>
</main>

<style>
	.brand {
		display: flex;
		justify-content: center;
	}
	.intro {
		margin-block: var(--space-2);
		color: var(--muted);
	}
	.message {
		color: var(--danger);
	}
	.leave {
		display: flex;
		justify-content: center;
		margin-top: var(--space-5);
	}
</style>
