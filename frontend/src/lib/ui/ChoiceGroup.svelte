<script lang="ts">
	interface Option {
		value: string;
		label: string;
		/** Language of the label, e.g. for language names. */
		lang?: string;
	}

	interface Props {
		/** Accessible name of the group, shown above it. */
		label: string;
		options: Option[];
		value?: string;
		/** Shown below the options and announced with the group. */
		error?: string;
		/** Help text below the options. */
		hint?: string;
	}

	let { label, options, value = $bindable(''), error, hint }: Props = $props();

	const id = $props.id();
	const describedBy = $derived(
		[error ? `${id}-error` : null, hint ? `${id}-hint` : null].filter(Boolean).join(' ') ||
			undefined
	);
</script>

<!-- Native radio buttons, ported from Gefuel's segmented control: arrow keys and screen readers work without extra code. -->
<fieldset aria-describedby={describedBy}>
	<legend>{label}</legend>
	<div class="options">
		{#each options as option (option.value)}
			<label lang={option.lang}>
				<input type="radio" name={id} value={option.value} bind:group={value} />
				<span>{option.label}</span>
			</label>
		{/each}
	</div>
	{#if error}<p id="{id}-error" class="error">{error}</p>{/if}
	{#if hint}<p id="{id}-hint" class="hint">{hint}</p>{/if}
</fieldset>

<style>
	fieldset {
		margin: 0;
		padding: var(--space-1) 0;
		border: 0;
		min-width: 0;
	}
	legend {
		padding: 0;
		margin-bottom: var(--space-1);
		font-size: var(--text-footnote);
		color: var(--muted);
	}
	.options {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	label {
		position: relative;
		flex: 1 1 6rem;
		display: flex;
		align-items: center;
		justify-content: center;
		min-height: var(--tap);
		padding-inline: var(--space-3);
		border: 1px solid var(--field-border);
		border-radius: var(--radius-control);
		background: var(--surface);
		color: var(--text);
		text-align: center;
		cursor: pointer;
	}
	input {
		position: absolute;
		inset: 0;
		opacity: 0;
		margin: 0;
		cursor: pointer;
	}
	label:has(input:checked) {
		border-color: var(--primary);
		background: var(--tint);
		color: var(--primary);
		font-weight: 600;
	}
	label:has(input:focus-visible) {
		outline: 3px solid var(--primary);
		outline-offset: 2px;
	}
	p {
		margin: var(--space-1) 0 0;
		font-size: var(--text-footnote);
	}
	.error {
		color: var(--danger);
	}
	.hint {
		color: var(--muted);
	}
</style>
