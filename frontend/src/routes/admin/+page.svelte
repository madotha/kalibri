<script lang="ts">
	import { onMount } from 'svelte';
	import { goto, invalidateAll, replaceState } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import {
		api,
		failureOf,
		fieldErrors,
		redirectFor,
		type AdminUserInfo,
		type CreatedInvitation,
		type InvitationInfo
	} from '#lib/api/client.ts';
	import { failureMessage, fieldMessage, oidcErrorMessage } from '#lib/api/messages.ts';
	import { dropDraft, readDraft, writeDraft } from '#lib/draft.ts';
	import InsecureNotice from '#lib/InsecureNotice.svelte';
	import { dayOf, formatDate } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { onPullRefresh } from '#lib/pwa/refresh.ts';
	import { canCopy, canShare } from '#lib/secure-context.ts';
	import { withStepUp } from '#lib/step-up.svelte.ts';
	import { Button, TextField } from '#lib/ui/index.ts';

	let { data } = $props();

	/**
	 * Verwaltung → Benutzer und Einladungen (admins only), ported from Gefuel: invite someone without an account (a link
	 * valid once for 7 days, shown once), see and revoke the open invitations, and per account: disable or enable,
	 * give or take the admin role, reset the password (a one-time password, shown once) or the second factor. Every
	 * change but revoking asks for the step-up when the last full sign-in is older than 10 minutes; disabling and the
	 * resets are confirmed first. Admins see accounts and how they sign in, never anything of their inventory.
	 */
	type Action = 'disable' | 'enable' | 'grant' | 'revoke' | 'password' | 'totp';

	const DRAFT = 'invitation';
	const meId = $derived(data.me?.id ?? '');

	let users = $state<AdminUserInfo[]>([]);
	let nextCursor = $state<string | null>(null);
	let invitations = $state<InvitationInfo[]>([]);
	let note = $state('');
	// The draft is read once the page is there, and kept from then on.
	let draftRead = $state(false);
	// The new link: shown once, the server keeps only a hash of its token.
	let created = $state<CreatedInvitation | null>(null);
	let copied = $state(false);
	// An action on an account that waits for "confirm".
	let confirming = $state<{ user: string; action: Action } | null>(null);
	// Shown once after a password reset, next to its account; memory only.
	let oneTimePassword = $state<{ user: string; password: string } | null>(null);
	let busy = $state(false);
	let message = $state('');
	let notice = $state('');
	let errors = $state<Record<string, string>>({});

	// Neither exists over plain http:// at a private address: the link is on screen to copy by hand.
	const copyable = canCopy();
	const shareable = canShare();

	$effect(() => {
		if (meId && draftRead) writeDraft(meId, DRAFT, { note });
	});

	async function fail(caught: unknown) {
		const failure = failureOf(caught);
		const target = redirectFor(failure);
		if (target) {
			await goto(resolve(target), { invalidateAll: true });
			return;
		}
		errors = fieldErrors(failure);
		// A cancelled step-up says nothing new; a field error stands at its field.
		message = failure.kind === 'step_up_required' || errors.note ? '' : failureMessage(failure);
	}

	async function loadUsers(after: string | null = null) {
		const result = await api.users(after);
		users = after === null ? result.users : [...users, ...result.users];
		nextCursor = result.next_cursor ?? null;
	}

	async function load() {
		try {
			invitations = await api.invitations();
			await loadUsers();
		} catch (caught) {
			await fail(caught);
		}
	}

	onPullRefresh(() => {
		message = '';
		return load();
	});

	onMount(async () => {
		if (meId) note = readDraft(meId, DRAFT, { note: '' })?.note ?? '';
		draftRead = true;
		const params = page.url.searchParams;
		const back = params.get('oidc');
		const refused = params.get('oidc_error');
		if (back !== null || refused !== null) {
			// Shown once: a reload does not repeat it.
			replaceState(resolve('/admin'), {});
		}
		await load();
		if (back === 'step_up') notice = m.sso_reauthenticated_notice();
		if (refused !== null) message = oidcErrorMessage(refused);
	});

	async function act(action: () => Promise<void>) {
		busy = true;
		message = '';
		notice = '';
		errors = {};
		try {
			await action();
		} catch (caught) {
			await fail(caught);
		} finally {
			busy = false;
		}
	}

	const more = () => act(() => loadUsers(nextCursor));

	function invite(event: SubmitEvent) {
		event.preventDefault();
		copied = false;
		return act(async () => {
			created = await withStepUp(() => api.createInvitation(note));
			note = '';
			dropDraft(meId, DRAFT);
			invitations = await api.invitations();
		});
	}

	const revokeInvitation = (invitation: InvitationInfo) =>
		act(async () => {
			await api.revokeInvitation(invitation.id);
			if (created?.id === invitation.id) created = null;
			notice = m.invitations_revoked();
			invitations = await api.invitations();
		});

	async function copy() {
		if (!created) return;
		try {
			await navigator.clipboard.writeText(created.link);
			copied = true;
		} catch {
			// No clipboard (permission, old browser): the link is on screen to copy by hand.
		}
	}

	async function share() {
		if (!created) return;
		try {
			await navigator.share({ title: m.invitations_share_title(), url: created.link });
		} catch {
			// Cancelled, or not possible: the link is on screen.
		}
	}

	const doneText: Record<Action, () => string> = {
		disable: m.admin_user_disabled_notice,
		enable: m.admin_user_enabled_notice,
		grant: m.admin_user_granted_notice,
		revoke: m.admin_user_revoked_notice,
		password: m.admin_password_reset_notice,
		totp: m.admin_totp_reset_notice
	};

	const label: Record<Action, () => string> = {
		disable: m.admin_disable,
		enable: m.admin_enable,
		grant: m.admin_grant,
		revoke: m.admin_revoke,
		password: m.admin_password_reset,
		totp: m.admin_totp_reset
	};

	/** Destructive actions are confirmed first; the others run at once. */
	const confirmText: Partial<Record<Action, () => string>> = {
		disable: m.admin_disable_confirm,
		password: m.admin_password_reset_confirm,
		totp: m.admin_totp_reset_confirm
	};

	function run(user: AdminUserInfo, action: Action) {
		confirming = null;
		oneTimePassword = null;
		return act(async () => {
			switch (action) {
				case 'disable':
				case 'enable':
					await withStepUp(() => api.setUserDisabled(user.id, action === 'disable'));
					break;
				case 'grant':
				case 'revoke':
					await withStepUp(() => api.setUserAdmin(user.id, action === 'grant'));
					break;
				case 'password': {
					const reset = await withStepUp(() => api.resetUserPassword(user.id));
					oneTimePassword = { user: user.id, password: reset.password };
					break;
				}
				case 'totp':
					await withStepUp(() => api.resetUserTotp(user.id));
					break;
			}
			notice = doneText[action]();
			// Removed one's own admin role: this page is no longer for this account.
			if (action === 'revoke' && user.id === meId) {
				await goto(resolve('/'), { invalidateAll: true });
				return;
			}
			await loadUsers();
			invitations = await api.invitations();
			if (user.id === meId) await invalidateAll();
		});
	}

	function ask(user: AdminUserInfo, action: Action) {
		message = notice = '';
		if (confirmText[action]) confirming = { user: user.id, action };
		else void run(user, action);
	}

	/** What an admin may do with an account: one's own only step down (the server refuses the rest too). */
	function accountActions(user: AdminUserInfo): Action[] {
		if (user.id === meId) return user.is_admin ? ['revoke'] : [];
		if (user.disabled) return ['enable'];
		return ['disable', user.is_admin ? 'revoke' : 'grant'];
	}

	/** Another admin's password or second factor: remove the role first. */
	function signInActions(user: AdminUserInfo): Action[] {
		if (user.id === meId || (user.is_admin && !user.disabled)) return [];
		const list: Action[] = [];
		if (user.has_password) list.push('password');
		if (user.totp_enabled) list.push('totp');
		return list;
	}

	function methods(user: AdminUserInfo): string {
		const list: string[] = [];
		if (user.has_password) list.push(m.admin_method_password());
		if (user.totp_enabled) list.push(m.admin_method_totp());
		if (user.single_sign_on > 0) list.push(m.admin_method_sso());
		return list.length > 0 ? list.join(', ') : m.admin_method_none();
	}

	function summary(user: AdminUserInfo): string {
		const parts = [user.is_admin ? m.admin_role_admin() : m.admin_role_member()];
		if (user.disabled) parts.push(m.admin_status_disabled());
		if (user.id === meId) parts.push(m.admin_you());
		return parts.join(' · ');
	}

	const lastActive = (user: AdminUserInfo): string =>
		user.last_active_at ? formatDate(dayOf(user.last_active_at)) : m.admin_never();
</script>

<main class="page">
	<p><a href={resolve('/')}>{m.action_back()}</a></p>
	<h1 class="page-title">{m.admin_title()}</h1>
	<InsecureNotice />

	<section aria-labelledby="invitations-title">
		<h2 id="invitations-title">{m.invitations_section()}</h2>
		<p class="intro">{m.invitations_intro()}</p>
		<form onsubmit={invite}>
			<TextField
				label={m.invitations_note()}
				bind:value={note}
				name="note"
				maxlength={100}
				enterkeyhint="go"
				hint={m.invitations_note_hint()}
				error={errors.note ? fieldMessage('note', errors.note) : undefined}
			/>
			<Button type="submit" disabled={busy}>{m.invitations_create()}</Button>
		</form>

		{#if created}
			<div class="card created">
				<TextField
					label={m.invitations_link()}
					value={created.link}
					readonly
					hint={m.invitations_link_hint({ date: formatDate(dayOf(created.expires_at)) })}
				/>
				{#if copyable || shareable}
					<div class="actions">
						{#if copyable}
							<Button variant="tinted" onclick={copy}>{m.invitations_copy()}</Button>
						{/if}
						{#if shareable}
							<Button variant="tinted" onclick={share}>{m.invitations_share()}</Button>
						{/if}
					</div>
				{/if}
				{#if copied}<p class="notice" role="status">{m.totp_copied()}</p>{/if}
			</div>
		{/if}

		<h3>{m.invitations_open_section()}</h3>
		{#if invitations.length === 0}
			<p class="intro">{m.invitations_none()}</p>
		{:else}
			<ul class="list">
				{#each invitations as invitation (invitation.id)}
					<li class="card row">
						<span class="text">
							<span class="name">{invitation.note ?? m.invitations_no_note()}</span>
							<span class="meta">
								{m.invitations_meta_by({
									username: invitation.created_by_username,
									date: formatDate(dayOf(invitation.expires_at))
								})}
							</span>
						</span>
						<Button
							variant="tinted"
							onclick={() => revokeInvitation(invitation)}
							disabled={busy}
							aria-label={m.invitations_revoke_label({
								note: invitation.note ?? m.invitations_no_note()
							})}
						>
							{m.invitations_revoke()}
						</Button>
					</li>
				{/each}
			</ul>
		{/if}
	</section>

	<section aria-labelledby="users-title">
		<h2 id="users-title">{m.admin_users_section()}</h2>
		<p class="intro">{m.admin_users_intro()}</p>
		<ul class="list">
			{#each users as user (user.id)}
				<li class="card user">
					<span class="text">
						<span class="name">{user.display_name}</span>
						<span class="meta">{user.username} · {summary(user)}</span>
					</span>
					<dl>
						<div>
							<dt>{m.admin_methods()}</dt>
							<dd>{methods(user)}</dd>
						</div>
						<div>
							<dt>{m.admin_last_active()}</dt>
							<dd>{lastActive(user)}</dd>
						</div>
					</dl>
					{#if user.must_change_password}
						<p class="meta">{m.admin_must_change_password()}</p>
					{/if}
					{#if oneTimePassword?.user === user.id}
						<div class="secret-box" role="status">
							<p class="meta">{m.admin_one_time_title()}</p>
							<code class="secret">{oneTimePassword.password}</code>
							<p class="meta">{m.admin_one_time_hint()}</p>
						</div>
					{/if}
					{#if confirming?.user === user.id}
						<p class="warning" role="alert">{confirmText[confirming.action]?.()}</p>
						<div class="actions">
							<Button variant="tinted" onclick={() => (confirming = null)}>
								{m.action_cancel()}
							</Button>
							<Button
								variant="danger"
								onclick={() => confirming && run(user, confirming.action)}
								disabled={busy}
							>
								{label[confirming.action]()}
							</Button>
						</div>
					{:else if accountActions(user).length + signInActions(user).length > 0}
						<div class="actions">
							{#each [...accountActions(user), ...signInActions(user)] as action (action)}
								<Button
									variant="tinted"
									onclick={() => ask(user, action)}
									disabled={busy}
									aria-label={m.admin_action_label({
										action: label[action](),
										name: user.username
									})}
								>
									{label[action]()}
								</Button>
							{/each}
						</div>
					{/if}
				</li>
			{/each}
		</ul>
		{#if nextCursor}
			<Button variant="tinted" onclick={more} disabled={busy}>{m.admin_more_users()}</Button>
		{/if}
	</section>

	{#if notice}<p class="notice" role="status">{notice}</p>{/if}
	{#if message}<p class="message" role="alert">{message}</p>{/if}
</main>

<style>
	a {
		display: inline-flex;
		align-items: center;
		min-height: var(--tap);
		color: var(--primary);
	}
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		margin-top: var(--space-5);
	}
	h2 {
		font-size: var(--text-title);
	}
	h3 {
		margin-block-start: var(--space-3);
		font-size: var(--text-body);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.intro,
	.meta,
	dt {
		color: var(--muted);
	}
	.meta {
		margin: 0;
		font-size: var(--text-footnote);
	}
	.list {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
	}
	.user,
	.created {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.text {
		display: flex;
		flex-direction: column;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.name {
		font-weight: 600;
	}
	dl {
		margin: 0;
	}
	dl div {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: var(--space-3);
		padding-block: var(--space-1);
	}
	dd {
		margin: 0;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.secret-box {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		padding: var(--space-3);
		border-radius: var(--radius-control);
		background: var(--tint);
	}
	.secret {
		font-size: var(--input-size);
		overflow-wrap: anywhere;
		user-select: all;
	}
	.warning {
		padding: var(--space-3);
		border-radius: var(--radius-control);
		background: var(--warn-bg);
		color: var(--warn);
	}
	.notice {
		margin-top: var(--space-4);
		color: var(--ok);
	}
	.message {
		margin-top: var(--space-4);
		color: var(--danger);
	}
</style>
