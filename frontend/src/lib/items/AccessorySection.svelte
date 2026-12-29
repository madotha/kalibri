<script lang="ts">
	import { resolve } from '$app/paths';
	import { api, type Item, type ItemAccessories, type Lists } from '#lib/api/client.ts';
	import { discreet, HIDDEN } from '#lib/discreet.svelte.ts';
	import { formatDate, formatMoney, formatNumber } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Button } from '#lib/ui/index.ts';
	import MountForm from './MountForm.svelte';
	import { Mounting } from './mounting.svelte.ts';
	import UnmountForm from './UnmountForm.svelte';
	import { itemName } from './view.ts';

	interface Props {
		/** The weapon. */
		item: Item;
		lists: Lists;
		userId: string;
		assigned: ItemAccessories;
		/** Accessories on no weapon. */
		free: Item[];
		reload: () => Promise<void>;
	}

	let { item, lists, userId, assigned, free, reload }: Props = $props();

	/** "Zubehör" of a weapon (concept/flows.md 5.3): what is on it now and what it is worth as configured. */
	const change = new Mounting(() => reload());
	let adding = $state(false);
	let removing = $state('');

	const name = (entry: Item) => itemName(entry, lists, discreet.on);
	const newHref = $derived(`${resolve('/items/new')}?host=${encodeURIComponent(item.id)}`);

	async function save(picked: string, on: string, note: string) {
		const done = await change.run(
			() => api.mount(picked, { host_id: item.id, from_host_id: null, on, note: note || null }),
			m.mount_saved()
		);
		if (done) adding = false;
		return done;
	}

	async function remove(accessory: string, on: string) {
		if (await change.run(() => api.unmount(accessory, item.id, on), m.mount_removed())) {
			removing = '';
		}
	}
</script>

<section class="card" aria-labelledby="accessories">
	<h2 id="accessories">{m.accessories_title()}</h2>
	{#if change.notice}<p class="notice" role="status">{change.notice}</p>{/if}
	{#if change.message}<p class="message" role="alert">{change.message}</p>{/if}

	{#if assigned.accessories.length === 0}
		<p class="hint">{m.accessories_none()}</p>
	{:else}
		<ul>
			{#each assigned.accessories as accessory (accessory.id)}
				<li>
					<div class="entry">
						<a href={resolve('/items/[id]', { id: accessory.id })}>
							<span class="name">{name(accessory)}</span>
							{#if accessory.mount}
								<span class="hint">
									{m.mount_since({ date: formatDate(accessory.mount.mounted_on) })}
									{#if accessory.mount.note}· {accessory.mount.note}{/if}
								</span>
							{/if}
						</a>
						<Button
							variant="tinted"
							aria-label={m.mount_remove_named({ name: name(accessory) })}
							onclick={() => (removing = accessory.id)}
						>
							{m.mount_remove()}
						</Button>
					</div>
					{#if removing === accessory.id}
						<UnmountForm
							name={name(accessory)}
							busy={change.busy}
							onremove={(on) => remove(accessory.id, on)}
							oncancel={() => (removing = '')}
						/>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}

	{#if assigned.value_rappen != null}
		<dl>
			<dt>{m.accessories_value()}</dt>
			<dd>{discreet.on ? HIDDEN : formatMoney(assigned.value_rappen)}</dd>
		</dl>
		{#if assigned.without_paid_price > 0 && !discreet.on}
			<p class="hint">
				{m.accessories_value_without_price({
					count: formatNumber(String(assigned.without_paid_price))
				})}
			</p>
		{/if}
	{/if}

	{#if adding}
		{#if free.length === 0}<p class="hint">{m.accessories_no_free()}</p>{/if}
		<MountForm
			label={m.accessories_pick()}
			options={free.map((f) => ({ id: f.id, label: name(f) }))}
			{userId}
			form="item.{item.id}.accessory"
			busy={change.busy}
			onsave={save}
			oncancel={() => (adding = false)}
		/>
	{:else}
		<div class="actions">
			<Button variant="tinted" onclick={() => (adding = true)}>{m.accessories_add()}</Button>
			<Button variant="tinted" href={newHref}>{m.accessories_new()}</Button>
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
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li + li {
		border-top: 1px solid var(--border);
	}
	.entry {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		padding: var(--space-2) 0;
	}
	a {
		display: flex;
		flex: 1;
		flex-direction: column;
		justify-content: center;
		min-width: 0;
		min-height: var(--tap);
		color: var(--primary);
		overflow-wrap: anywhere;
	}
	.name {
		font-weight: 600;
	}
	dl {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: var(--space-2);
		margin: 0;
	}
	dd {
		margin: 0;
		font-weight: 600;
		font-variant-numeric: tabular-nums;
	}
	.hint,
	dt {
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
