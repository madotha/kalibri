<script lang="ts">
	import { resolve } from '$app/paths';
	import { api, type Item, type Lists } from '#lib/api/client.ts';
	import { discreet } from '#lib/discreet.svelte.ts';
	import { formatDate } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button } from '#lib/ui/index.ts';
	import MountForm from './MountForm.svelte';
	import { Mounting } from './mounting.svelte.ts';
	import UnmountForm from './UnmountForm.svelte';
	import { itemName } from './view.ts';

	interface Props {
		/** The accessory. */
		item: Item;
		lists: Lists;
		userId: string;
		/** The active weapons. */
		weapons: Item[];
		reload: () => Promise<void>;
	}

	let { item, lists, userId, weapons, reload }: Props = $props();

	/** "Zugeordnet zu" of an accessory (concept/flows.md 5.3): assign, move to another weapon, remove. */
	const change = new Mounting(() => reload());
	let changing = $state(false);
	let removing = $state(false);

	const name = (entry: Item) => itemName(entry, lists, discreet.on);
	const host = $derived(weapons.find((w) => w.id === item.mount?.host_id));
	const others = $derived(
		weapons.filter((w) => w.id !== item.mount?.host_id).map((w) => ({ id: w.id, label: name(w) }))
	);

	async function save(picked: string, on: string, note: string) {
		const from = item.mount?.host_id ?? null;
		const done = await change.run(
			() => api.mount(item.id, { host_id: picked, from_host_id: from, on, note: note || null }),
			m.mount_saved()
		);
		if (done) changing = false;
		return done;
	}

	async function remove(from: string, on: string) {
		if (await change.run(() => api.unmount(item.id, from, on), m.mount_removed())) {
			removing = false;
		}
	}
</script>

<section class="card" aria-labelledby="mount">
	<h2 id="mount">{m.mount_title()}</h2>
	{#if change.notice}<p class="notice" role="status">{change.notice}</p>{/if}
	{#if change.message}<p class="message" role="alert">{change.message}</p>{/if}

	{#if item.mount}
		<p class="current">
			<a href={resolve('/items/[id]', { id: item.mount.host_id })}>
				{host ? name(host) : m.mount_weapon()}
			</a>
			<span class="hint">
				{m.mount_since({ date: formatDate(item.mount.mounted_on) })}
				{#if item.mount.note}· {item.mount.note}{/if}
			</span>
		</p>
	{:else}
		<p class="hint">{m.mount_none()}</p>
	{/if}

	{#if changing}
		{#if others.length === 0}<p class="hint">{m.mount_no_weapons()}</p>{/if}
		<MountForm
			label={m.mount_weapon()}
			options={others}
			{userId}
			form="item.{item.id}.mount"
			busy={change.busy}
			onsave={save}
			oncancel={() => (changing = false)}
		/>
	{:else if removing && item.mount}
		<UnmountForm
			name={name(item)}
			busy={change.busy}
			onremove={(on) => remove(item.mount!.host_id, on)}
			oncancel={() => (removing = false)}
		/>
	{:else}
		<div class="actions">
			<Button variant="tinted" onclick={() => (changing = true)}>
				{item.mount ? m.mount_change() : m.mount_assign()}
			</Button>
			{#if item.mount}
				<Button variant="tinted" onclick={() => (removing = true)}>{m.mount_remove()}</Button>
			{/if}
		</div>
	{/if}
</section>

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		margin-bottom: var(--space-4);
	}
	h2 {
		font-size: var(--text-body);
	}
	.current {
		display: flex;
		flex-direction: column;
		overflow-wrap: anywhere;
	}
	a {
		display: inline-flex;
		align-items: center;
		min-height: var(--tap);
		color: var(--primary);
		font-weight: 600;
	}
	.hint {
		color: var(--muted);
		font-size: var(--text-footnote);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.notice {
		color: var(--ok);
	}
	.message {
		color: var(--danger);
	}
</style>
