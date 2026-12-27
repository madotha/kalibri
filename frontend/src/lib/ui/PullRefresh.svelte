<script lang="ts">
	import { pullToRefresh } from '#lib/motion/refresh.ts';
	import { amount, time } from '#lib/motion/values.ts';

	/**
	 * Pulling the page down loads it again, in an installed app: a round mark comes down with the finger, is full where
	 * letting go refreshes, and turns until everything is there. Ported from Gefuel.
	 */
	interface Props {
		/** Asked at the first touch: nothing is open that would be in the way. */
		enabled: (under: Element) => boolean;
		/** Loads the page again; resolves when that is done. */
		refresh: () => Promise<void>;
		/** What a screen reader hears meanwhile. */
		busyLabel: string;
	}

	let { enabled, refresh, busyLabel }: Props = $props();

	/** Null: nothing is pulled. */
	let share = $state<number | null>(null);
	let busy = $state(false);

	async function run() {
		busy = true;
		// Long enough to be seen, also when everything is there at once.
		const seen = new Promise((done) => setTimeout(done, time('refresh-least')));
		try {
			await Promise.all([refresh(), seen]);
		} finally {
			busy = false;
		}
	}

	$effect(() =>
		pullToRefresh({
			enabled: (under) => !busy && enabled(under),
			far: () => amount('refresh-far'),
			move: (now) => (share = now),
			release: (go) => {
				share = null;
				if (go) void run();
			}
		})
	);
</script>

<div
	class={['pull', { held: share !== null, busy, full: busy || (share ?? 0) >= 1 }]}
	style:--share={busy ? 1 : Math.min(share ?? 0, 1.3)}
	data-pull-refresh={busy ? 'busy' : share === null ? 'rest' : share >= 1 ? 'full' : 'pulled'}
	aria-hidden="true"
>
	<svg viewBox="0 0 24 24" width="22" height="22">
		<path d="M20 12a8 8 0 1 1-2.3-5.6M20 3v5h-5" />
	</svg>
</div>
<div class="visually-hidden" role="status">{busy ? busyLabel : ''}</div>

<style>
	.pull {
		position: fixed;
		z-index: 11;
		top: env(safe-area-inset-top, 0px);
		left: 50%;
		display: grid;
		place-items: center;
		width: 2.5rem;
		height: 2.5rem;
		margin-left: -1.25rem;
		border-radius: 50%;
		background: var(--surface);
		box-shadow: var(--shadow);
		color: var(--muted);
		opacity: min(1, var(--share) * 1.6);
		transform: translateY(calc(-3rem + var(--share) * 4rem));
		transition:
			transform 200ms ease-out,
			opacity 200ms ease-out;
		pointer-events: none;
	}
	.pull:not(.held, .busy) {
		visibility: hidden;
		transition:
			transform 200ms ease-in,
			opacity 200ms ease-in,
			visibility 0s 200ms;
	}
	/* Under the finger, not behind it. */
	.held {
		transition: none;
	}
	.full {
		color: var(--primary);
	}
	svg {
		fill: none;
		stroke: currentColor;
		stroke-width: 2.2;
		stroke-linecap: round;
		stroke-linejoin: round;
		transform: rotate(calc(var(--share) * 270deg));
	}
	.busy svg {
		animation: turn 0.9s linear infinite;
	}
	@keyframes turn {
		from {
			transform: rotate(270deg);
		}
		to {
			transform: rotate(630deg);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.pull,
		.pull:not(.held, .busy) {
			transition: none;
		}
		.busy svg {
			animation: none;
		}
	}
</style>
