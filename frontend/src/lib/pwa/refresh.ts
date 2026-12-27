import { onDestroy } from 'svelte';

/**
 * Pulling down loads the open page again. The account is loaded again by the layout, so a page that shows only that needs
 * nothing here. A page or part that loads data of its own names how it loads it. A load must not overwrite what the
 * person has typed or chosen and not yet saved. Ported from Gefuel.
 */
const loaders = new Set<() => unknown>();

/** Call it while the component is made; it ends with it. */
export function onPullRefresh(load: () => unknown): void {
	loaders.add(load);
	onDestroy(() => loaders.delete(load));
}

/** Loads what the open parts have named. A part that fails says so itself. */
export async function reloadParts(): Promise<void> {
	await Promise.allSettled([...loaders].map(async (load) => load()));
}
