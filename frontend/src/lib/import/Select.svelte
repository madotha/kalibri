<script lang="ts">
	interface Props {
		label: string;
		options: { value: string; label: string }[];
		value: string;
		onchange: (value: string) => void;
		error?: string;
	}

	let { label, options, value, onchange, error }: Props = $props();

	const id = $props.id();
</script>

<!-- The browser's own select: works with the keyboard and on a phone without extra code. -->
<div class="field">
	<label for={id}>{label}</label>
	<select
		{id}
		aria-invalid={error ? 'true' : undefined}
		aria-describedby={error ? `${id}-error` : undefined}
		bind:value={() => value, (next) => onchange(next)}
	>
		{#each options as option (option.value)}
			<option value={option.value}>{option.label}</option>
		{/each}
	</select>
	{#if error}<p id="{id}-error" class="error">{error}</p>{/if}
</div>

<style>
	.field {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		min-width: 0;
	}
	label,
	p {
		margin: 0;
		font-size: var(--text-footnote);
		color: var(--muted);
	}
	select {
		width: 100%;
		min-height: var(--tap);
		padding: 0 var(--space-2);
		border: 1px solid var(--field-border);
		border-radius: var(--radius-control);
		background: var(--surface);
		color: var(--text);
		font: inherit;
		font-size: var(--input-size);
	}
	select[aria-invalid='true'] {
		border-color: var(--danger);
	}
	.error {
		color: var(--danger);
	}
</style>
