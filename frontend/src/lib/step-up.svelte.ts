import { failureOf } from './api/client.ts';

/**
 * Step-up: a route that needs a fresh sign-in answers 403 step_up_required. `withStepUp` then opens the dialog
 * (StepUpDialog, mounted once in the layout), and after the password (and code) were accepted runs the action once
 * more. Cancelling the dialog rejects with the original failure, so the page shows nothing new.
 */
interface Pending {
	done: (confirmed: boolean) => void;
}

/** The open request, if any; the dialog shows while it is set. */
export const stepUp = $state<{ pending: Pending | null }>({ pending: null });

/** Asks for the step-up; resolves true once it was accepted, false when cancelled. */
export function askForStepUp(): Promise<boolean> {
	// One dialog at a time: a second request waits for the same answer.
	const open = stepUp.pending;
	return new Promise((resolve) => {
		stepUp.pending = {
			done: (confirmed) => {
				open?.done(confirmed);
				stepUp.pending = null;
				resolve(confirmed);
			}
		};
	});
}

/** Runs `action`; when it needs a step-up, asks for it and runs it once more. */
export async function withStepUp<T>(action: () => Promise<T>): Promise<T> {
	try {
		return await action();
	} catch (error) {
		if (failureOf(error).kind !== 'step_up_required') throw error;
		if (!(await askForStepUp())) throw error;
		return await action();
	}
}
