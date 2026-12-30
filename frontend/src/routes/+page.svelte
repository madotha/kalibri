<script lang="ts">
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import {
		api,
		type ItemKind,
		type Lists,
		type Overview,
		type RecoveryKitStatus
	} from '#lib/api/client.ts';
	import { failureMessage } from '#lib/api/messages.ts';
	import { failureHere } from '#lib/ammo/fail.ts';
	import LowBadge from '#lib/ammo/LowBadge.svelte';
	import { calibreName } from '#lib/ammo/view.ts';
	import { discreet, HIDDEN } from '#lib/discreet.svelte.ts';
	import { formatCount, formatMoney } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { lastLogin } from '#lib/session.svelte.ts';
	import { signOut } from '#lib/sign-out.ts';
	import { Button, DiscreetSwitch, LanguageSwitch, Logo } from '#lib/ui/index.ts';

	/**
	 * Start page with the overview (concept/flows.md 9, R-04, R-09): open tasks, the stock per calibre with its low-stock
	 * marks, the items per kind and the values, what is in the trash, then the way to every part. Discreet mode hides
	 * counts and values. The numbers come from one answer (`GET /overview`, never cached); an admin also sees the tasks
	 * of the instance (the recovery kit, the backup key on the server). Pulling down loads them again.
	 */
	let { data } = $props();

	let overview = $state<Overview | null>(null);
	let lists = $state<Lists | null>(null);
	let kit = $state<RecoveryKitStatus | null>(null);
	let loadMessage = $state('');
	let message = $state('');
	/** Few recovery codes left: time for new ones. */
	const RECOVERY_LOW = 3;

	let asked = 0;
	async function load() {
		if (!data.me) return;
		const mine = ++asked;
		const admin = data.me.is_admin;
		try {
			const [o, l, k] = await Promise.all([
				api.overview(),
				api.lists(),
				admin ? api.recoveryKitStatus() : Promise.resolve(null)
			]);
			if (mine !== asked) return;
			[overview, lists, kit] = [o, l, k];
			loadMessage = '';
		} catch (caught) {
			const failure = await failureHere(caught);
			if (failure && mine === asked) loadMessage = failureMessage(failure);
		}
	}

	onMount(() => void load());
	onPullRefresh(load);

	async function leave() {
		const failure = await signOut();
		message = failure ? failureMessage(failure) : '';
	}

	const count = (value: number) => (discreet.on ? HIDDEN : formatCount(value));
	const KINDS: Record<ItemKind, () => string> = {
		shooting: m.lists_kind_shooting,
		blade: m.lists_kind_blade,
		tool: m.lists_kind_tool,
		accessory: m.lists_kind_accessory,
		other: m.lists_kind_other
	};

	interface Task {
		text: string;
		href?: string;
		warning?: boolean;
	}
	const tasks = $derived.by((): Task[] => {
		if (!overview) return [];
		const t = overview.tasks;
		const list: Task[] = [];
		if (!t.data_key_available) list.push({ text: m.home_task_key_closed(), warning: true });
		if (kit) {
			if (!kit.created_at)
				list.push({ text: m.home_task_kit_missing(), href: resolve('/security'), warning: true });
			else if (!kit.confirmed_at)
				list.push({ text: m.home_task_kit_unconfirmed(), href: resolve('/security') });
			if (kit.backup_identity_on_server && kit.confirmed_at)
				list.push({ text: m.home_task_backup_key() });
		}
		if (t.unassigned_accessories > 0)
			list.push({
				text: discreet.on
					? m.accessories_task_hidden()
					: m.accessories_task({ count: formatCount(t.unassigned_accessories) }),
				href: `${resolve('/items')}?unassigned=true`
			});
		if (t.items_to_complete > 0)
			list.push({
				text: discreet.on
					? m.home_task_to_complete_hidden()
					: m.home_task_to_complete({ count: formatCount(t.items_to_complete) }),
				href: resolve('/items')
			});
		if (t.low_stock_calibres > 0)
			list.push({
				text: discreet.on
					? m.home_task_low_stock_hidden()
					: m.home_task_low_stock({ count: formatCount(t.low_stock_calibres) }),
				href: resolve('/ammo')
			});
		if (t.boxes_without_price > 0)
			list.push({
				text: discreet.on
					? m.home_task_without_price_hidden()
					: m.home_task_without_price({ count: formatCount(t.boxes_without_price) }),
				href: resolve('/ammo')
			});
		return list;
	});
	const inTrash = $derived(
		overview ? overview.trash.items + overview.trash.boxes + overview.trash.sessions : 0
	);
</script>

<main class="page">
	{#if data.me}
		<header>
			<Logo size={40} />
			<DiscreetSwitch />
		</header>
		<h1 class="page-title">{m.home_title()}</h1>
		<p class="muted">{m.home_signed_in({ name: data.me.display_name })}</p>
		<Button size="large" href={resolve('/sessions/new')}>{m.ses_new()}</Button>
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
		{#if loadMessage}<p class="message" role="alert">{loadMessage}</p>{/if}

		{#if overview}
			<section aria-labelledby="tasks-title">
				<h2 id="tasks-title">{m.home_tasks()}</h2>
				{#if tasks.length === 0}
					<p class="muted">{m.home_tasks_none()}</p>
				{:else}
					<ul class="tasks">
						{#each tasks as task (task.text)}
							<li class={{ warning: task.warning }}>
								{#if task.href}
									<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- resolved above, some with a query -->
									<a href={task.href}>{task.text}</a>
								{:else}
									{task.text}
								{/if}
							</li>
						{/each}
					</ul>
				{/if}
			</section>

			<section aria-labelledby="stock-title">
				<h2 id="stock-title">{m.home_stock()}</h2>
				{#if overview.ammo.calibres.length === 0}
					<p class="muted">{m.home_stock_none()}</p>
				{:else}
					<ul class="rows">
						{#each overview.ammo.calibres as calibre (calibre.calibre_id)}
							<li>
								<span class="name">{calibreName(lists, calibre.calibre_id)}</span>
								<span class="muted">
									{m.ammo_summary({ rounds: count(calibre.rounds), boxes: count(calibre.boxes) })}
									{#if !discreet.on}· {formatMoney(calibre.value_rappen)}{/if}
								</span>
								{#if calibre.low}
									<LowBadge threshold={discreet.on ? undefined : calibre.low_stock_rounds} />
								{/if}
							</li>
						{/each}
					</ul>
				{/if}
			</section>

			<section aria-labelledby="items-title">
				<h2 id="items-title">{m.home_items()}</h2>
				{#if overview.items.kinds.length === 0}
					<p class="muted">{m.home_items_none()}</p>
				{:else}
					<ul class="rows">
						{#each overview.items.kinds as kind (kind.kind)}
							<li>
								<span class="name">{KINDS[kind.kind]()}</span>
								<span class="muted">{count(kind.count)}</span>
							</li>
						{/each}
					</ul>
				{/if}
				{#if overview.items.totals.borrowed + overview.items.totals.disposed > 0}
					<p class="muted">
						{m.items_totals_apart({
							borrowed: count(overview.items.totals.borrowed),
							disposed: count(overview.items.totals.disposed)
						})}
					</p>
				{/if}
			</section>

			<section aria-labelledby="values-title">
				<h2 id="values-title">{m.home_values()}</h2>
				{#if discreet.on}
					<p class="muted">{m.home_values_hidden()}</p>
				{:else}
					<dl>
						<dt>{m.home_value_items()}</dt>
						<dd>{formatMoney(overview.items.totals.paid_rappen)}</dd>
						<dt>{m.home_value_ammo()}</dt>
						<dd>{formatMoney(overview.ammo.value_rappen)}</dd>
						<dt>{m.home_value_total()}</dt>
						<dd class="total">{formatMoney(overview.value_rappen)}</dd>
					</dl>
					{#if overview.items.totals.without_paid_price > 0}
						<p class="muted">
							{m.items_totals_without_price({
								count: formatCount(overview.items.totals.without_paid_price)
							})}
						</p>
					{/if}
				{/if}
			</section>

			{#if inTrash > 0}
				<p class="muted">
					{m.home_trash_count({
						items: count(overview.trash.items),
						boxes: count(overview.trash.boxes),
						sessions: count(overview.trash.sessions)
					})}
				</p>
			{/if}
		{:else if !loadMessage}
			<p role="status">{m.setup_loading()}</p>
		{/if}

		<nav class="menu" aria-label={m.home_menu()}>
			<Button href={resolve('/sessions')}>{m.ses_title()}</Button>
			<Button href={resolve('/items')}>{m.items_title()}</Button>
			<Button href={resolve('/ammo')}>{m.ammo_title()}</Button>
			<Button variant="tinted" href={resolve('/lists')}>{m.lists_title()}</Button>
			<Button variant="tinted" href={resolve('/import')}>{m.imp_title()}</Button>
			<Button variant="tinted" href={resolve('/export')}>{m.home_export()}</Button>
			<Button variant="tinted" href={resolve('/trash')}>{m.trash_title()}</Button>
			<Button variant="tinted" href={resolve('/security')}>{m.security_title()}</Button>
			{#if data.me.is_admin}
				<Button variant="tinted" href={resolve('/admin')}>{m.admin_title()}</Button>
			{/if}
			<Button variant="tinted" onclick={leave}>{m.sign_out()}</Button>
		</nav>
	{:else}
		<div class="start">
			<Logo size={96} />
			<h1 class="page-title">{m.app_name()}</h1>
			<p class="muted">{m.home_intro()}</p>
		</div>
	{/if}
	{#if message}<p class="message" role="alert">{message}</p>{/if}
	<LanguageSwitch />
</main>

<style>
	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		margin-bottom: var(--space-2);
	}
	.start {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-3);
		text-align: center;
	}
	.muted {
		color: var(--muted);
	}
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin: var(--space-4) 0;
	}
	h2 {
		font-size: var(--text-body);
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.tasks li {
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-control);
		background: var(--tint);
		color: var(--primary);
	}
	.tasks li.warning {
		background: var(--warn-bg);
		color: var(--warn);
	}
	.tasks a {
		display: flex;
		align-items: center;
		min-height: var(--tap);
		color: inherit;
	}
	.rows li {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: var(--space-1) var(--space-2);
	}
	.name {
		font-weight: 600;
	}
	dl {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		gap: var(--space-2) var(--space-3);
		margin: 0;
	}
	dd {
		margin: 0;
		text-align: right;
	}
	.total {
		font-weight: 600;
	}
	.menu {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		margin: var(--space-4) 0;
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
