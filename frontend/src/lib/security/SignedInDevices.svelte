<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, failureOf, redirectFor, type SessionInfo } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import { formatDateTime } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { Button } from '#lib/ui/index.ts';

	/**
	 * The account's signed-in devices (concept/security-and-privacy.md 4.1, T4): device, sign-in and last use; "Abmelden"
	 * for one of the others, "Alle anderen abmelden" for the rest ("lost phone"). This device is marked and signs out
	 * through the start page. Nothing typed here, so a pull to refresh loads it all again.
	 */
	let sessions = $state<SessionInfo[] | null>(null);
	let busy = $state(false);
	let message = $state('');
	let notice = $state('');

	const others = $derived(sessions?.filter((session) => !session.current) ?? []);

	async function fail(caught: unknown) {
		const failure = failureOf(caught);
		const target = redirectFor(failure);
		if (target) {
			await goto(resolve(target), { invalidateAll: true });
			return;
		}
		message = failureMessage(failure);
	}

	async function load() {
		try {
			sessions = await api.sessions();
			// A failure before (no connection) is over.
			message = '';
		} catch (caught) {
			await fail(caught);
		}
	}

	onPullRefresh(load);
	onMount(load);

	async function act(action: () => Promise<void>) {
		busy = true;
		message = '';
		notice = '';
		try {
			await action();
			await load();
		} catch (caught) {
			await fail(caught);
		} finally {
			busy = false;
		}
	}

	const end = (id: string) =>
		act(async () => {
			await api.endSession(id);
			notice = m.security_devices_ended();
		});

	const endOthers = () =>
		act(async () => {
			const { ended } = await api.endOtherSessions();
			notice = m.security_devices_others_ended({ count: ended });
		});
</script>

<p class="intro">{m.security_devices_intro()}</p>
{#if sessions}
	<ul class="card devices">
		{#each sessions as session (session.id)}
			<li>
				<span class="device">
					{session.user_agent || m.security_devices_unknown()}
					{#if session.current}<strong>{m.security_devices_this()}</strong>{/if}
				</span>
				<span class="when">
					{m.security_devices_since({
						date: formatDateTime(session.signed_in_at),
						last: formatDateTime(session.last_seen_at)
					})}
				</span>
				{#if !session.current}
					<Button variant="tinted" onclick={() => end(session.id)} disabled={busy}>
						{m.security_devices_end()}
					</Button>
				{/if}
			</li>
		{/each}
	</ul>
	{#if others.length > 0}
		<Button variant="danger" onclick={endOthers} disabled={busy}>
			{m.security_devices_end_others()}
		</Button>
	{:else}
		<p class="intro">{m.security_devices_none_other()}</p>
	{/if}
{:else if !message}
	<p class="intro" role="status">{m.setup_loading()}</p>
{/if}
{#if notice}<p class="notice" role="status">{notice}</p>{/if}
{#if message}<p class="message" role="alert">{message}</p>{/if}

<style>
	.intro,
	.when {
		color: var(--muted);
	}
	.devices {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.devices li {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
	}
	.device {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		overflow-wrap: anywhere;
	}
	.notice {
		color: var(--ok);
	}
	.message {
		color: var(--danger);
	}
</style>
