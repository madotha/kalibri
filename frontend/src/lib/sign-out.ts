import { goto } from '$app/navigation';
import { resolve } from '$app/paths';
import { api, failureOf } from './api/client.ts';
import { dropDrafts } from './draft.ts';
import { known, lastLogin } from './session.svelte.ts';

/**
 * Signs out: ends the session, leaves no draft and no account in memory, and goes to the sign-in page. Without a
 * session there is nothing to end; any other failure is returned for the page to say (and nothing is dropped).
 */
export async function signOut(): Promise<ReturnType<typeof failureOf> | null> {
	try {
		await api.logout();
	} catch (error) {
		const failure = failureOf(error);
		if (failure.kind !== 'unauthorized') return failure;
	}
	dropDrafts();
	known.me = null;
	lastLogin.me = null;
	lastLogin.failedCodeAttempts = 0;
	lastLogin.recoveryCodesLeft = null;
	await goto(resolve('/login'), { invalidateAll: true });
	return null;
}
