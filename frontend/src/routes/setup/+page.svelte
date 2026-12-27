<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, failureOf, fieldErrors, redirectFor, type Failure } from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { dropDraft, readDraft, writeDraft } from '#lib/draft.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { signOut } from '#lib/sign-out.ts';
	import { Button, ChoiceGroup, Logo, TextField } from '#lib/ui/index.ts';
	import { languages } from '#lib/ui/languages.ts';

	let { data } = $props();

	/**
	 * The first-run wizard, ported from Gefuel and cut to what Kalibri has today. Step 1, the new password, is done on
	 * /password before the wizard starts. The order follows concept/flows.md 8; later steps add theirs here:
	 * - 'second-factor' before 'instance': TOTP set-up (M0.11);
	 * - 'recovery-kit' before 'instance': the keys for data and backups, confirmed as stored (M1.1, M0.15); the wizard
	 *   cannot be finished without it;
	 * - 'import' after 'instance': the optional import of the old sheets (M1.13).
	 * The last step's button finishes the wizard.
	 */
	type Step = 'instance';
	const steps: Step[] = ['instance'];
	let index = $state(0);
	const step = $derived(steps[index]);
	const last = $derived(index === steps.length - 1);

	const DRAFT = 'setup';
	const userId = $derived(data.me?.id);

	/** Not before: the answers would replace what is typed. */
	let ready = $state(false);
	let name = $state('');
	let language = $state('de');
	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});

	const error = (field: string) => (errors[field] ? fieldMessage(field, errors[field]) : undefined);

	async function fail(failure: Failure) {
		const target = redirectFor(failure);
		if (target) {
			await goto(resolve(target), { invalidateAll: true });
			return;
		}
		errors = fieldErrors(failure);
		message = failureMessage(failure);
	}

	onMount(async () => {
		try {
			const settings = await api.instanceSettings();
			const values = {
				instance_name: settings.instance_name,
				default_language: settings.default_language
			};
			const draft = userId ? readDraft(userId, DRAFT, values) : null;
			name = (draft ?? values).instance_name;
			language = (draft ?? values).default_language;
		} catch (caught) {
			await fail(failureOf(caught));
		} finally {
			ready = true;
		}
	});

	$effect(() => {
		if (ready && userId)
			writeDraft(userId, DRAFT, { instance_name: name, default_language: language });
	});

	async function saveInstance(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		message = '';
		errors = {};
		try {
			await api.updateInstanceSettings({ instance_name: name, default_language: language });
			if (last) await finish();
			else index += 1;
		} catch (caught) {
			await fail(failureOf(caught));
		} finally {
			busy = false;
		}
	}

	async function finish() {
		await api.completeSetup();
		if (userId) dropDraft(userId, DRAFT);
		await goto(resolve('/'), { invalidateAll: true });
	}

	async function leave() {
		const failure = await signOut();
		message = failure ? failureMessage(failure) : '';
	}
</script>

<main class="page">
	<div class="brand"><Logo size={64} /></div>
	{#if ready}
		<p class="step">
			{m.setup_step({ current: String(index + 2), total: String(steps.length + 1) })}
		</p>
	{/if}

	{#if !ready}
		<p class="intro" role="status">{m.setup_loading()}</p>
	{:else if step === 'instance'}
		<h1 class="page-title">{m.setup_instance_title()}</h1>
		<p class="intro">{m.setup_instance_intro()}</p>
		<form onsubmit={saveInstance}>
			<TextField
				label={m.setup_instance_name()}
				bind:value={name}
				maxlength={100}
				autocomplete="off"
				hint={m.setup_instance_name_hint()}
				error={error('instance_name')}
				required
			/>
			<ChoiceGroup
				label={m.setup_language()}
				options={languages}
				bind:value={language}
				hint={m.setup_language_hint()}
				error={error('default_language')}
			/>
			{#if message}<p class="message" role="alert">{message}</p>{/if}
			<Button type="submit" size="large" disabled={busy}>
				{last ? m.setup_finish() : m.action_continue()}
			</Button>
		</form>
	{/if}
	<div class="leave">
		<Button variant="plain" onclick={leave}>{m.sign_out()}</Button>
	</div>
</main>

<style>
	.brand {
		display: flex;
		justify-content: center;
	}
	.step {
		margin-top: var(--space-4);
		font-size: var(--text-footnote);
		font-weight: 600;
		color: var(--muted);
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
	.leave {
		display: flex;
		justify-content: center;
		margin-top: var(--space-5);
	}
</style>
