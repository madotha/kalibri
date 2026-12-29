<script lang="ts">
	import { resolve } from '$app/paths';
	import { failureMessage } from '#lib/api/messages.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { lastLogin } from '#lib/session.svelte.ts';
	import { signOut } from '#lib/sign-out.ts';
	import { Button, LanguageSwitch, Logo } from '#lib/ui/index.ts';

	let { data } = $props();

	let message = $state('');
	/** Few recovery codes left: time for new ones. */
	const RECOVERY_LOW = 3;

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
			{#if lastLogin.failedCodeAttempts > 0}
				<p class="warning" role="status">
					{m.home_failed_codes({ count: lastLogin.failedCodeAttempts })}
				</p>
			{/if}
			{#if lastLogin.recoveryCodesLeft !== null && lastLogin.recoveryCodesLeft <= RECOVERY_LOW}
				<p class="warning" role="status">
					{m.home_recovery_low({ count: lastLogin.recoveryCodesLeft })}
				</p>
			{/if}
			<Button href={resolve('/items')}>{m.items_title()}</Button>
			<Button href={resolve('/ammo')}>{m.ammo_title()}</Button>
			<Button variant="tinted" href={resolve('/lists')}>{m.lists_title()}</Button>
			<Button variant="tinted" href={resolve('/import')}>{m.imp_title()}</Button>
			<Button variant="tinted" href={resolve('/export')}>{m.home_export()}</Button>
			<Button variant="tinted" href={resolve('/security')}>{m.security_title()}</Button>
			{#if data.me.is_admin}
				<Button variant="tinted" href={resolve('/admin')}>{m.admin_title()}</Button>
			{/if}
			<Button variant="tinted" onclick={leave}>{m.sign_out()}</Button>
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
	.warning {
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-control);
		background: var(--warn-bg);
		color: var(--warn);
	}
	.message {
		color: var(--danger);
	}
</style>
