import type { Me } from './api/client.ts';

/**
 * The account as the last sign-in in this tab returned it. The password page needs it: while the password must be
 * changed, the server refuses GET /me. With a second factor also how the code step went: wrong codes since the last
 * accepted one (a hint that someone else knows the password) and the recovery codes left. Kept in memory only,
 * never stored.
 */
export const lastLogin = $state<{
	me: Me | null;
	failedCodeAttempts: number;
	recoveryCodesLeft: number | null;
}>({ me: null, failedCodeAttempts: 0, recoveryCodesLeft: null });

/**
 * The account as the last answer of GET /me gave it. Without a connection the layout's load hands it on, so a page that
 * is loaded again in place (pull to refresh) keeps what it shows and what is typed. Memory only, never stored.
 */
export const known: { me: Me | null } = { me: null };
