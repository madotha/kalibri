import { failureOf, type Failure, type ItemSensitive, type Revealed } from '#lib/api/client.ts';

/**
 * A class A value on the screen (concept/security-and-privacy.md 4.3): fetched on a tap, held in memory only, and
 * dropped again after 30 seconds, on a second tap, when the page is left or the app goes into the background. Never in
 * a store, a draft, the URL or a cache: `GET …/sensitive` answers `no-store`, and the service worker never answers
 * `/api` (src/lib/pwa/cache-rules.ts).
 */
export const SHOWN_FOR_MS = 30_000;

export type SensitiveField = keyof ItemSensitive;

/** What the field shows. */
export type Shown =
	| { state: 'masked' }
	| { state: 'loading' }
	| { state: 'readable'; value: string }
	/** "nicht entschlüsselbar": the data key is closed, or the value does not open. */
	| { state: 'unreadable' }
	/** Nothing stored (any more). */
	| { state: 'none' }
	/** The request failed: rate limit (with the seconds to wait), no connection, signed out. */
	| { state: 'failed'; failure: Failure };

export function shownOf(revealed: Revealed | null | undefined): Shown {
	if (!revealed) return { state: 'none' };
	return revealed.state === 'readable'
		? { state: 'readable', value: revealed.value }
		: { state: 'unreadable' };
}

/**
 * One revealed field. `show` fetches the item's values and keeps only this field's; `hide` forgets it. `onchange` is
 * told every change, so a component can show it; the value lives here and in what the component renders, nowhere else.
 */
export class Reveal {
	#shown: Shown = { state: 'masked' };
	#timer: ReturnType<typeof setTimeout> | null = null;
	/** Answers that arrive after `hide` are dropped. */
	#asked = 0;

	readonly #fetch: () => Promise<ItemSensitive>;
	readonly #field: SensitiveField;
	readonly #onchange: (shown: Shown) => void;

	constructor(
		fetch: () => Promise<ItemSensitive>,
		field: SensitiveField,
		onchange: (shown: Shown) => void
	) {
		this.#fetch = fetch;
		this.#field = field;
		this.#onchange = onchange;
	}

	get shown(): Shown {
		return this.#shown;
	}

	#set(shown: Shown): void {
		this.#shown = shown;
		this.#onchange(shown);
	}

	async show(): Promise<void> {
		const asked = ++this.#asked;
		this.#set({ state: 'loading' });
		let next: Shown;
		try {
			next = shownOf((await this.#fetch())[this.#field]);
		} catch (caught) {
			next = { state: 'failed', failure: failureOf(caught) };
		}
		if (asked !== this.#asked) return;
		this.#set(next);
		this.#clearTimer();
		this.#timer = setTimeout(() => this.hide(), SHOWN_FOR_MS);
	}

	hide(): void {
		this.#asked++;
		this.#clearTimer();
		if (this.#shown.state !== 'masked') this.#set({ state: 'masked' });
	}

	#clearTimer(): void {
		if (this.#timer !== null) clearTimeout(this.#timer);
		this.#timer = null;
	}
}
