<script lang="ts">
	import { addDays, dateOf, dateText } from '#lib/number.ts';
	import TextField from './TextField.svelte';

	interface Props {
		label: string;
		/** `YYYY-MM-DD`; empty while what is typed is no day. */
		value: string;
		/** Today (`YYYY-MM-DD`): completes a day typed without its year. */
		today: string;
		hint?: string;
		error?: string;
	}

	let { label, value = $bindable(), today, hint, error }: Props = $props();

	/** A day typed as text ("26.12."); arrow up and down step by a day (concept/flows.md 3.2). */
	let typed = $state<string | null>(null);
	let field = $state<HTMLDivElement>();
	const shown = $derived(typed ?? (value ? dateText(value) : ''));

	export function focus() {
		const input = field?.querySelector('input');
		input?.focus();
		input?.select();
	}

	function keydown(event: KeyboardEvent) {
		if (event.ctrlKey || event.metaKey || event.altKey) return;
		// Enter alone never saves the form.
		if (event.key === 'Enter') event.preventDefault();
		if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
		event.preventDefault();
		value = addDays(value || today, event.key === 'ArrowUp' ? 1 : -1);
		typed = null;
	}
</script>

<div bind:this={field}>
	<TextField
		{label}
		{hint}
		{error}
		autocomplete="off"
		bind:value={
			() => shown,
			(text) => {
				typed = text;
				value = dateOf(text, today) ?? '';
			}
		}
		onblur={() => {
			if (typed !== null && value) typed = null;
		}}
		onkeydown={keydown}
	/>
</div>
