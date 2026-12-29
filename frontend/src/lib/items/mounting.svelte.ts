import { goto } from '$app/navigation';
import { resolve } from '$app/paths';
import { failureOf, fieldErrors, redirectFor } from '#lib/api/client.ts';
import { failureMessage, fieldMessage } from '#lib/api/messages.ts';

/**
 * One change of an assignment at a time, with what went wrong. A refusal loads the page's data again: an assignment
 * changed elsewhere is shown as it is now, never overwritten silently.
 */
export class Mounting {
	busy = $state(false);
	message = $state('');
	notice = $state('');
	readonly #reload: () => Promise<void>;

	constructor(reload: () => Promise<void>) {
		this.#reload = reload;
	}

	async run(change: () => Promise<unknown>, said: string): Promise<boolean> {
		if (this.busy) return false;
		this.busy = true;
		this.message = '';
		this.notice = '';
		try {
			await change();
			await this.#reload();
			this.notice = said;
			return true;
		} catch (caught) {
			const failure = failureOf(caught);
			const to = redirectFor(failure);
			if (to) {
				await goto(resolve(to), { invalidateAll: true });
				return false;
			}
			const [rejected] = Object.entries(fieldErrors(failure));
			await this.#reload();
			this.message = rejected ? fieldMessage(rejected[0], rejected[1]) : failureMessage(failure);
			return false;
		} finally {
			this.busy = false;
		}
	}
}
