// Single-page app: no server rendering, no prerendering; adapter-static writes the index.html fallback.
import { redirect } from '@sveltejs/kit';
import { resolve } from '$app/paths';
import { api, failureOf, type Failure, type Me } from '#lib/api/client.ts';
import { gate } from '#lib/gate.ts';

export const ssr = false;
export const prerender = false;

export interface LayoutData {
	me: Me | null;
	/** Why there is no account: signed out, a password to change first, no connection. */
	failure: Failure | null;
}

/** Loads the account and sends the browser where it belongs (sign-in, new password, wizard, home). */
export async function load({ url, fetch }: { url: URL; fetch: typeof globalThis.fetch }) {
	let me: Me | null = null;
	let failure: Failure | null = null;
	try {
		me = await api.me(fetch);
	} catch (caught) {
		failure = failureOf(caught);
	}
	const target = gate(url.pathname, me, failure);
	if (target !== null) redirect(307, resolve(target));
	return { me, failure } satisfies LayoutData;
}
