import { dropDraft, readDraft, writeDraft, type DraftValues } from './draft.ts';

/**
 * The draft of one form, as a shared component (concept/flows.md 1, "Drafts"): `values` is what the form binds to; while
 * it differs from what the form started with, it is kept on this device (draft.ts), and the next visit starts from it.
 * Saving or discarding drops it. Never a password or a class A value: draft.ts leaves those out whatever is handed
 * over, and forms keep such fields outside `values` anyway.
 *
 * Create it while the component is made (it watches `values` with an effect that ends with the component).
 */
export class FormDraft<Values extends DraftValues> {
	values: Values = $state() as Values;
	#initial: Values = $state() as Values;
	readonly #user: string;
	readonly #form: string;

	/**
	 * `accept` decides whether a stored draft still fits, e.g. that it was typed over the version of the item that is
	 * shown now (a draft of an older version would undo what was saved since).
	 */
	constructor(
		user: string,
		form: string,
		initial: Values,
		accept: (draft: Values, initial: Values) => boolean = () => true
	) {
		this.#user = user;
		this.#form = form;
		this.#initial = { ...initial };
		const draft = readDraft(user, form, initial);
		this.values = draft !== null && accept(draft, initial) ? draft : { ...initial };
		$effect(() => this.keep());
	}

	/** Whether anything differs from what the form started with. */
	get changed(): boolean {
		return JSON.stringify(this.values) !== JSON.stringify(this.#initial);
	}

	/** Stores the values while they differ from the start, else drops the draft. */
	keep(): void {
		if (this.changed) writeDraft(this.#user, this.#form, $state.snapshot(this.values));
		else dropDraft(this.#user, this.#form);
	}

	/** Saved: the draft goes, and the form starts again from `next` (what was saved, or an empty form). */
	saved(next: Values = this.#initial): void {
		dropDraft(this.#user, this.#form);
		this.#initial = { ...next };
		this.values = { ...next };
	}

	/** Discarded: the draft goes and the form is as it started. */
	discard(): void {
		this.saved(this.#initial);
	}
}
