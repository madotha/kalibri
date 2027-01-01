<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, failureOf, redirectFor, type AuditEntry } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import { formatDateTime } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { Button } from '#lib/ui/index.ts';
	import { actionLabel } from './audit.ts';

	interface Props {
		/** `own`: the user's own entries; `instance`: an admin's view of the instance (with who acted). */
		scope: 'own' | 'instance';
	}

	let { scope }: Props = $props();

	/**
	 * The audit log (concept/security-and-privacy.md 9, T4), newest first, 50 at a time with "Ältere Einträge": when,
	 * what and from which address. A pull to refresh starts again at the newest.
	 */
	let entries = $state<AuditEntry[] | null>(null);
	let cursor = $state<string | null>(null);
	let busy = $state(false);
	let message = $state('');

	const fetchPage = (before?: string) =>
		scope === 'own' ? api.ownAudit(before) : api.instanceAudit(before);

	async function load(before?: string) {
		busy = true;
		message = '';
		try {
			const page = await fetchPage(before);
			entries = before && entries ? [...entries, ...page.entries] : page.entries;
			cursor = page.next_cursor ?? null;
		} catch (caught) {
			const failure = failureOf(caught);
			const target = redirectFor(failure);
			if (target) {
				await goto(resolve(target), { invalidateAll: true });
				return;
			}
			message = failureMessage(failure);
		} finally {
			busy = false;
		}
	}

	onPullRefresh(() => load());
	onMount(() => load());
</script>

{#if entries}
	{#if entries.length === 0}
		<p class="intro">{m.security_log_empty()}</p>
	{:else}
		<ol class="card log">
			{#each entries as entry (entry.id)}
				<li>
					<span class="what">{actionLabel(entry.action)}</span>
					<span class="when">
						{formatDateTime(entry.at)}{#if scope === 'instance'}
							· {entry.username ?? m.security_log_nobody()}{/if}{#if entry.ip}
							· {m.security_log_from({ ip: entry.ip })}{/if}
					</span>
				</li>
			{/each}
		</ol>
	{/if}
	{#if cursor}
		<Button variant="tinted" onclick={() => load(cursor ?? undefined)} disabled={busy}>
			{m.security_log_more()}
		</Button>
	{/if}
{:else if !message}
	<p class="intro" role="status">{m.setup_loading()}</p>
{/if}
{#if message}<p class="message" role="alert">{message}</p>{/if}

<style>
	.intro,
	.when {
		color: var(--muted);
	}
	.log {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.log li {
		display: flex;
		flex-direction: column;
	}
	.when {
		overflow-wrap: anywhere;
	}
	.message {
		color: var(--danger);
	}
</style>
