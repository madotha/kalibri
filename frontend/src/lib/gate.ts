import type { Failure, Me } from './api/client.ts';

/** Pages of the first-run flow, the forced second-factor set-up and the sign-in. */
export type Gate = '/' | '/login' | '/password' | '/setup' | '/second-factor';

const GATES: string[] = ['/login', '/password', '/setup', '/second-factor'];

/** Pages for visitors without an account: the invitation page (M0.13). */
const PUBLIC = new Set(['/invite']);

/**
 * Whether a pull reloads the page: not on the sign-in, first-run and invitation pages, which are a form each and have
 * nothing to load again.
 */
export const pullsToRefresh = (path: string): boolean => !GATES.includes(path) && !PUBLIC.has(path);

const adminPage = (path: string) => path === '/admin' || path.startsWith('/admin/');

/**
 * Where the app should be, given the account (or why there is none). Convenience only: the server decides what each
 * session may do. Returns null to stay on `path`. Ported from Gefuel.
 *
 * The administration is for admins only (the server refuses everyone else anyway). A signed-in account may open an
 * invitation link: the page says that the new account signs it out.
 *
 * Order: a new password first, then the second factor when the instance requires it (inside the wizard for an admin
 * who has not finished it, else on its own page), then the wizard, then home.
 */
export function gate(path: string, me: Me | null, failure: Failure | null): Gate | null {
	// The invitation page works without a session, and with any session: the new account replaces it, also one that
	// must change its password or set up its second factor.
	if (PUBLIC.has(path)) return null;
	let target: Gate | null = null;
	if (me) {
		if (me.must_change_password) target = '/password';
		else if (me.second_factor_setup_required)
			target = me.setup_pending ? '/setup' : '/second-factor';
		else if (me.setup_pending) target = '/setup';
		else if (GATES.includes(path)) target = '/';
		else if (adminPage(path) && !me.is_admin) target = '/';
	} else if (failure?.kind === 'unauthorized') {
		target = '/login';
	} else if (failure?.kind === 'password_change_required') {
		target = '/password';
	} else if (failure?.kind === 'second_factor_required') {
		target = '/second-factor';
	}
	return target === path ? null : target;
}
