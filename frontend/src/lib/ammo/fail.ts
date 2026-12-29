import { goto } from '$app/navigation';
import { resolve } from '$app/paths';
import { failureOf, redirectFor, type Failure } from '#lib/api/client.ts';

/** The failure behind `caught`; null when it sent the user elsewhere (signed out, password, second factor). */
export async function failureHere(caught: unknown): Promise<Failure | null> {
	const failure = failureOf(caught);
	const to = redirectFor(failure);
	if (!to) return failure;
	await goto(resolve(to), { invalidateAll: true });
	return null;
}
