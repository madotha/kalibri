<script lang="ts">
	import { m } from '#lib/paraglide/messages.js';
	import { decimalText } from '#lib/number.ts';
	import Button from './Button.svelte';
	import NumberInput from './NumberInput.svelte';

	interface Props {
		label: string;
		value?: string;
		/** The smallest and largest number the buttons go to; typing is checked on saving. */
		min?: number;
		max?: number;
		unit?: string;
		hint?: string;
		error?: string;
		/** Typical values as buttons below (concept/flows.md 1, "Numbers"). */
		chips?: number[];
	}

	let {
		label,
		value = $bindable(''),
		min = 0,
		max = 1_000_000,
		unit,
		hint,
		error,
		chips = []
	}: Props = $props();

	/** A whole number with −/+ and direct typing. */
	const number = $derived.by(() => {
		const text = decimalText(value);
		return text !== null && /^\d{1,9}$/.test(text) ? Number(text) : null;
	});

	const step = (by: number) => {
		value = String(Math.min(max, Math.max(min, number === null ? min : number + by)));
	};
</script>

<div class="stepper">
	<div class="line">
		<Button
			variant="tinted"
			aria-label={m.stepper_less({ label })}
			disabled={number !== null && number <= min}
			onclick={() => step(-1)}
		>
			<span aria-hidden="true">−</span>
		</Button>
		<NumberInput {label} mode="numeric" decimals={0} {unit} {error} bind:value />
		<Button
			variant="tinted"
			aria-label={m.stepper_more({ label })}
			disabled={number !== null && number >= max}
			onclick={() => step(1)}
		>
			<span aria-hidden="true">+</span>
		</Button>
	</div>
	{#if chips.length > 0}
		<div class="chips">
			{#each chips as chip (chip)}
				<Button
					variant="outline"
					aria-label={m.stepper_set({ label, value: String(chip) })}
					aria-pressed={number === chip}
					onclick={() => (value = String(chip))}
				>
					{chip}
				</Button>
			{/each}
		</div>
	{/if}
	{#if hint}<p class="hint">{hint}</p>{/if}
</div>

<style>
	.stepper {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		min-width: 0;
	}
	.line {
		display: flex;
		align-items: flex-start;
		gap: var(--space-2);
	}
	/* The buttons sit beside the field, below its label. */
	.line > :global(button) {
		margin-top: calc(var(--text-footnote) * 1.45 + var(--space-2));
	}
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.chips > :global([aria-pressed='true']) {
		background: var(--tint);
	}
	.hint {
		font-size: var(--text-footnote);
		color: var(--muted);
	}
</style>
