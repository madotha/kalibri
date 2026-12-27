import type { Failure, Me } from './api/client.ts';

/** Pages of the first-run flow, the forced second-factor set-up and the sign-in. */
export type Gate = '/' | '/login' | '/password' | '/setup' | '/second-factor';

const GATES: string[] = ['/login', '/password', '/setup', '/second-factor'];

/**
 * Where the app should be, given the account (or why there is none). Convenience only: the server decides what each
 * session may do. Returns null to stay on `path`. Ported from Gefuel, without the invitation page (M0.13).
 *
 * Order: a new password first, then the second factor when the instance requires it (inside the wizard for an admin
 * who has not finished it, else on its own page), then the wizard, then home.
 */
export function gate(path: string, me: Me | null, failure: Failure | null): Gate | null {
	let target: Gate | null = null;
	if (me) {
		if (me.must_change_password) target = '/password';
		else if (me.second_factor_setup_required)
			target = me.setup_pending ? '/setup' : '/second-factor';
		else if (me.setup_pending) target = '/setup';
		else if (GATES.includes(path)) target = '/';
	} else if (failure?.kind === 'unauthorized') {
		target = '/login';
	} else if (failure?.kind === 'password_change_required') {
		target = '/password';
	} else if (failure?.kind === 'second_factor_required') {
		target = '/second-factor';
	}
	return target === path ? null : target;
}
