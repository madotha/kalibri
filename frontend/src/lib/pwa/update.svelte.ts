import { dev } from '$app/env';
import { canInstall } from '#lib/secure-context.ts';
import { SKIP_WAITING, watchForUpdate, type WorkerLike } from './update.ts';

/** `waiting` is set while a new version of the app waits to take over. */
export const update: { waiting: WorkerLike | null } = $state({ waiting: null });

let started = false;
let look: (() => Promise<unknown>) | null = null;

/**
 * Registers the service worker, where the browser allows one (not over plain http:// at a private address), and watches
 * for new versions of the app; call once when the app is open. Ported from Gefuel.
 */
export function startUpdateWatch(): void {
	// The development server has no built worker.
	if (started || dev || !canInstall()) return;
	started = true;
	const container = navigator.serviceWorker;
	void (async () => {
		let registration: ServiceWorkerRegistration | undefined;
		try {
			registration = await container.register('/service-worker.js');
		} catch {
			// Refused (private window, a certificate the browser does not trust): the app works without.
		}
		if (!registration) return;
		watchForUpdate(
			registration,
			() => container.controller !== null,
			(worker) => (update.waiting = worker)
		);
		look = () => registration.update().catch(() => undefined);
		// Look for a new version when the app comes back to the foreground.
		document.addEventListener('visibilitychange', () => {
			if (document.visibilityState === 'visible') lookForUpdate();
		});
	})();
}

/** Asks for a new version; if there is one, `update.waiting` is set as soon as it is loaded. */
export function lookForUpdate(): void {
	void look?.();
}

/** Lets the waiting version take over, then reloads. Called when the person taps "Reload". */
export function applyUpdate(): void {
	const waiting = update.waiting;
	if (!waiting) return;
	navigator.serviceWorker.addEventListener('controllerchange', () => location.reload(), {
		once: true
	});
	waiting.postMessage(SKIP_WAITING);
}
