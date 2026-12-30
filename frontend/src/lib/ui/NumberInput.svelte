<script lang="ts">
	import { fitsDecimals } from '#lib/number.ts';

	interface Props {
		/** Visible label; every input has one. */
		label: string;
		/** The text as typed; src/lib/number.ts reads it. */
		value?: string;
		/** `decimal` for amounts and prices, `numeric` for counts such as rounds. */
		mode?: 'decimal' | 'numeric';
		unit?: string;
		/** Help text below the input. */
		hint?: string;
		/** Shown below the input and announced; marks the input invalid. */
		error?: string;
		name?: string;
		enterkeyhint?: 'next' | 'done' | 'go' | 'send';
		/** Decimals that can be typed; more are refused at the key. */
		decimals?: number;
		/** The label is there for assistive technology only (a table has a column header). */
		hideLabel?: boolean;
	}

	let {
		label,
		value = $bindable(''),
		mode = 'decimal',
		unit,
		hint,
		error,
		name,
		enterkeyhint = 'next',
		decimals,
		hideLabel = false
	}: Props = $props();

	const id = $props.id();
	const describedBy = $derived(
		[error && `${id}-error`, hint && `${id}-hint`].filter(Boolean).join(' ') || undefined
	);

	/** Only digits and separators, and no decimal too many. A pasted text goes through and is checked on saving. */
	function filter(event: InputEvent & { currentTarget: HTMLInputElement }) {
		const { data, inputType, currentTarget: input } = event;
		if (inputType !== 'insertText' || data === null) return;
		const start = input.selectionStart ?? input.value.length;
		const end = input.selectionEnd ?? start;
		const next = input.value.slice(0, start) + data + input.value.slice(end);
		if (/[^\d.,'’\s]/.test(data) || (decimals !== undefined && !fitsDecimals(next, decimals))) {
			event.preventDefault();
		}
	}
</script>

<!-- Never type="number": it rejects the decimal comma in some browsers and languages. -->
<div class="field">
	<label for={id} class={{ 'visually-hidden': hideLabel }}>{label}</label>
	<span class="value">
		<input
			{id}
			{name}
			type="text"
			inputmode={mode}
			{enterkeyhint}
			autocomplete="off"
			spellcheck="false"
			aria-invalid={error ? 'true' : undefined}
			aria-describedby={describedBy}
			onbeforeinput={filter}
			bind:value
		/>
		{#if unit}<span class="unit">{unit}</span>{/if}
	</span>
	{#if error}<p id="{id}-error" class="error">{error}</p>{/if}
	{#if hint}<p id="{id}-hint" class="hint">{hint}</p>{/if}
</div>

<style>
	.field {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		flex: 1;
		min-width: 0;
		padding-block: var(--space-1);
	}
	label,
	p {
		font-size: var(--text-footnote);
	}
	label,
	.unit,
	.hint {
		color: var(--muted);
	}
	.value {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	input {
		width: 100%;
		min-width: 0;
		min-height: var(--tap);
		padding: 0 var(--space-3);
		border: 1px solid var(--field-border);
		border-radius: var(--radius-control);
		background: var(--surface);
		font-size: var(--input-size);
		font-variant-numeric: tabular-nums;
		text-align: end;
	}
	input:focus-visible {
		border-color: var(--primary);
		outline-width: 2px;
		outline-offset: 0;
	}
	input[aria-invalid='true'] {
		border-color: var(--danger);
		color: var(--danger);
	}
	.error {
		color: var(--danger);
	}
</style>
