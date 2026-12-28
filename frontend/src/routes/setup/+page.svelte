<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import { goto, invalidateAll } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, failureOf, fieldErrors, redirectFor, type Failure } from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { dropDraft, readDraft, writeDraft } from '#lib/draft.ts';
	import InsecureNotice from '#lib/InsecureNotice.svelte';
	import { m } from '#lib/paraglide/messages.js';
	import RecoveryKit from '#lib/recovery-kit/RecoveryKit.svelte';
	import { signOut } from '#lib/sign-out.ts';
	import TotpEnrol from '#lib/totp/TotpEnrol.svelte';
	import { Button, ChoiceGroup, Logo, TextField } from '#lib/ui/index.ts';
	import { languages } from '#lib/ui/languages.ts';

	let { data } = $props();

	/**
	 * The first-run wizard, ported from Gefuel and cut to what Kalibri has today. Step 1, the new password, is done on
	 * /password before the wizard starts. The order follows concept/flows.md 8:
	 * - 'second-factor': TOTP set-up (M0.11); left out when the account has one already. While the instance requires
	 *   it the server refuses the other steps until it is done; otherwise it can be skipped;
	 * - 'recovery-kit' (M1.1): make the kit (step-up), download or print it, confirm that it is stored away from the
	 *   server. It has no skip: the server refuses to finish the wizard before the confirmation;
	 * - 'instance': name and language;
	 * - later steps add theirs here: 'import' after 'instance' (M1.13).
	 * The last step's button finishes the wizard.
	 */
	type Step = 'second-factor' | 'recovery-kit' | 'instance';
	// Decided once when the wizard opens, so that finishing the set-up does not renumber the steps.
	const steps: Step[] = untrack(() =>
		data.me?.second_factor_enabled
			? ['recovery-kit', 'instance']
			: ['second-factor', 'recovery-kit', 'instance']
	);
	const secondFactorRequired = $derived(data.me?.second_factor_setup_required === true);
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

	/** The instance settings load when their step comes: before the second factor the server refuses them. */
	let loaded = $state(false);
	async function loadInstance() {
		if (loaded) return;
		loaded = true;
		ready = false;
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
	}

	onMount(() => {
		if (step === 'instance') void loadInstance();
		else ready = true;
	});

	async function next() {
		message = '';
		errors = {};
		// The account changed (a second factor now): the step-up dialog asks for a code from here on.
		if (step === 'second-factor') await invalidateAll();
		index += 1;
		if (step === 'instance') await loadInstance();
	}

	$effect(() => {
		if (ready && loaded && userId)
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
			else await next();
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
		<InsecureNotice />
	{/if}

	{#if !ready}
		<p class="intro" role="status">{m.setup_loading()}</p>
	{:else if step === 'second-factor'}
		<h1 class="page-title">{m.second_factor_title()}</h1>
		<p class="intro">
			{secondFactorRequired ? m.second_factor_required_intro() : m.setup_second_factor_optional()}
		</p>
		<TotpEnrol ondone={next} />
		{#if !secondFactorRequired}
			<div class="skip">
				<Button variant="plain" onclick={next}>{m.setup_second_factor_skip()}</Button>
			</div>
		{/if}
		{#if message}<p class="message" role="alert">{message}</p>{/if}
	{:else if step === 'recovery-kit'}
		<h1 class="page-title">{m.recovery_kit_title()}</h1>
		<RecoveryKit wizard ondone={next} />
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
	.skip {
		display: flex;
		justify-content: center;
		margin-top: var(--space-3);
	}
	.leave {
		display: flex;
		justify-content: center;
		margin-top: var(--space-5);
	}
</style>
