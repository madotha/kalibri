<script lang="ts">
	import { resolve } from '$app/paths';
	import { api, failureOf, type Event, type Lists } from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import { failureHere } from '#lib/ammo/fail.ts';
	import { formatCount, formatDate } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button } from '#lib/ui/index.ts';
	import { copyText, resultTable } from './model.ts';
	import Result from './Result.svelte';
	import { copyLabels, eventPlace, resultLabels } from './view.ts';

	interface Props {
		event: Event;
		lists: Lists;
		onupdated: (event: Event) => void;
		reload: () => Promise<void>;
	}

	let { event, lists, onupdated, reload }: Props = $props();

	/** A final event: read-only, shown from its snapshot; a text to copy and "bezahlt" per participant. */
	const view = $derived(event.settlement ?? null);
	const table = $derived(view ? resultTable(view, resultLabels()) : null);
	const nameOf = (id: string) => {
		const person = event.participants.find((p) => p.id === id);
		return person?.is_self ? m.ev_me() : (person?.name ?? '');
	};
	const names = $derived((view?.participant_ids ?? []).map(nameOf));
	const payers = $derived(
		(view?.participant_ids ?? []).filter((id, column) => {
			const person = event.participants.find((p) => p.id === id);
			return person && !person.is_self && (view?.total.shares[column] ?? 0) > 0;
		})
	);
	const open = $derived(
		payers.filter((id) => !event.participants.find((p) => p.id === id)?.paid_on).length
	);

	let busy = $state(false);
	let message = $state('');
	let asking = $state(false);
	let copied = $state('');
	/** The text shown when the clipboard is not there (plain HTTP, permission refused). */
	let fallback = $state<{ id: string; text: string } | null>(null);

	async function copy(id: string, column: number) {
		if (!view) return;
		const text = copyText(
			{ title: event.name, date: event.date, where: eventPlace(lists, event) },
			nameOf(id),
			column,
			view,
			copyLabels()
		);
		copied = '';
		fallback = null;
		try {
			await navigator.clipboard.writeText(text);
			copied = m.ev_copied({ name: nameOf(id) });
		} catch {
			fallback = { id, text };
		}
	}

	async function act(action: () => Promise<Event>) {
		busy = true;
		message = '';
		try {
			onupdated(await action());
		} catch (caught) {
			if (failureOf(caught).kind === 'network') message = m.ses_offline();
			else {
				const failure = await failureHere(caught);
				if (failure) message = failureMessage(failure);
				await reload();
			}
		} finally {
			busy = false;
			asking = false;
		}
	}

	const selectAll = (node: HTMLTextAreaElement) => {
		node.focus();
		node.select();
	};

	const id = $props.id();
</script>

<p class="status">
	{m.ev_final()} · {formatDate(event.date)}
	{#if eventPlace(lists, event)}· {eventPlace(lists, event)}{/if}
</p>
{#if payers.length > 0}
	<p role="status">
		<strong>
			{open === 0
				? m.ev_all_paid()
				: m.ev_unpaid({ unpaid: formatCount(open), payers: formatCount(payers.length) })}
		</strong>
	</p>
{/if}
{#if event.note}<p class="muted">{event.note}</p>{/if}
{#if message}<p class="message" role="alert">{message}</p>{/if}

{#if view && table}
	<section aria-labelledby="{id}-result">
		<h2 id="{id}-result">{m.ev_result()}</h2>
		<Result {table} {names} />
	</section>

	<section aria-labelledby="{id}-people">
		<h2 id="{id}-people">{m.ev_participants()}</h2>
		{#if copied}<p class="notice" role="status">{copied}</p>{/if}
		{#each view.participant_ids as participant, column (participant)}
			{const person = $derived(event.participants.find((p) => p.id === participant))}
			<div class="entry">
				<div class="top-line">
					<span class="name">{nameOf(participant)}</span>
					{#if payers.includes(participant) || person?.paid_on}
						<label class="check">
							<input
								type="checkbox"
								checked={Boolean(person?.paid_on)}
								disabled={busy}
								aria-label={m.ev_paid_of({
									name: nameOf(participant),
									state: person?.paid_on
										? m.ev_paid_on({ date: formatDate(person.paid_on) })
										: m.ev_paid()
								})}
								onchange={(e) => {
									const paid = e.currentTarget.checked;
									void act(() => api.setPaid(event.id, participant, paid, event.version));
								}}
							/>
							<span>
								{person?.paid_on ? m.ev_paid_on({ date: formatDate(person.paid_on) }) : m.ev_paid()}
							</span>
						</label>
					{/if}
					<Button
						variant="tinted"
						aria-label={m.ev_copy_for({ name: nameOf(participant) })}
						onclick={() => copy(participant, column)}
					>
						{m.ev_copy()}
					</Button>
				</div>
				{#if fallback?.id === participant}
					<div class="area">
						<label for="{id}-text">{m.ev_copy_manual()}</label>
						<textarea id="{id}-text" rows="8" readonly value={fallback.text} {@attach selectAll}
						></textarea>
					</div>
				{/if}
			</div>
		{/each}
	</section>
{/if}

<section aria-labelledby="{id}-shooting">
	<h2 id="{id}-shooting">{m.ev_shooting()}</h2>
	{#each event.sessions as session (session.id)}
		<a class="link" href={resolve('/sessions/[id]', { id: session.id })}>
			{formatDate(session.date)}
		</a>
	{/each}
</section>

{#if asking}
	<div class="warning" role="alert">
		<p>{m.ev_reopen_confirm()}</p>
		<div class="actions">
			<Button variant="tinted" onclick={() => (asking = false)}>{m.action_cancel()}</Button>
			<Button disabled={busy} onclick={() => act(() => api.reopenEvent(event.id, event.version))}>
				{m.ev_reopen()}
			</Button>
		</div>
	</div>
{:else}
	<div class="actions">
		<Button variant="outline" onclick={() => (asking = true)}>{m.ev_reopen()}</Button>
	</div>
{/if}
