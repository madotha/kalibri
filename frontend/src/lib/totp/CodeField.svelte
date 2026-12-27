<script lang="ts">
	import { m } from '#lib/paraglide/messages.js';
	import { Button, TextField } from '#lib/ui/index.ts';

	interface Props {
		/** The typed code; the caller clears it after each try. Never kept in a draft. */
		value?: string;
		/** A recovery code instead of a code from the app (letters: no numeric keypad). */
		recovery?: boolean;
		error?: string;
		/** Offers the switch between a code from the app and a recovery code. */
		allowRecovery?: boolean;
	}

	let {
		value = $bindable(''),
		recovery = $bindable(false),
		error,
		allowRecovery = true
	}: Props = $props();

	function toggle() {
		recovery = !recovery;
		value = '';
	}
</script>

{#if recovery}
	<TextField
		label={m.totp_recovery_label()}
		bind:value
		name="recovery-code"
		autocomplete="off"
		autocapitalize="none"
		spellcheck="false"
		maxlength={20}
		enterkeyhint="done"
		hint={m.totp_recovery_hint()}
		{error}
		required
	/>
{:else}
	<TextField
		label={m.totp_code_label()}
		bind:value
		name="one-time-code"
		inputmode="numeric"
		autocomplete="one-time-code"
		pattern="[0-9 ]*"
		maxlength={7}
		enterkeyhint="done"
		{error}
		required
	/>
{/if}
{#if allowRecovery}
	<div class="toggle">
		<Button variant="plain" onclick={toggle}>
			{recovery ? m.totp_use_app_code() : m.totp_use_recovery()}
		</Button>
	</div>
{/if}

<style>
	.toggle {
		display: flex;
		justify-content: flex-start;
	}
</style>
