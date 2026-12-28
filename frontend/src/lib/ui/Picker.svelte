<script lang="ts">
	import { m } from '#lib/paraglide/messages.js';
	import { nameKey } from '#lib/lists/name-key.ts';

	interface Option {
		id: string;
		label: string;
		/** Other spellings that find it. */
		aliases?: string[];
	}

	interface Props {
		label: string;
		/** What can be picked, in the order shown (hidden entries are left out by the caller). */
		options: Option[];
		/** The picked option: its label stays in the field. Without it the field is empty again after each pick. */
		selected?: string;
		onpick: (id: string) => void;
		/** Makes an entry from the typed text and returns its ID, or null when it could not. Without it none is offered. */
		oncreate?: (name: string) => Promise<string | null>;
		error?: string;
		hint?: string;
	}

	let { label, options, selected, onpick, oncreate, error, hint }: Props = $props();

	/**
	 * A field with type-ahead over a list (combobox of WAI-ARIA): arrows and Enter pick, Escape closes, and a name that
	 * is not there is made from the list itself (concept/flows.md 1).
	 */
	const id = $props.id();
	let query = $state('');
	let open = $state(false);
	let active = $state(0);
	let busy = $state(false);

	const key = $derived(nameKey(query));
	const found = $derived(
		options.filter(
			(option) =>
				key === '' ||
				[option.label, ...(option.aliases ?? [])].some((name) => nameKey(name).includes(key))
		)
	);
	const exact = $derived(
		options.some((option) =>
			[option.label, ...(option.aliases ?? [])].some((name) => nameKey(name) === key)
		)
	);
	const creatable = $derived(oncreate !== undefined && key !== '' && !exact);
	const count = $derived(found.length + (creatable ? 1 : 0));
	const shown = $derived(
		open ? query : (options.find((option) => option.id === selected)?.label ?? '')
	);
	const describedBy = $derived(
		[error && `${id}-error`, hint && `${id}-hint`].filter(Boolean).join(' ') || undefined
	);

	function close() {
		open = false;
		query = '';
		active = 0;
	}

	function show() {
		if (open) return;
		query = '';
		active = 0;
		open = true;
	}

	async function choose(index: number) {
		if (busy) return;
		if (index < found.length) {
			onpick(found[index].id);
			close();
			return;
		}
		if (!creatable || !oncreate) return;
		busy = true;
		const made = await oncreate(query.trim());
		busy = false;
		if (made !== null) {
			onpick(made);
			close();
		}
	}

	function keydown(event: KeyboardEvent) {
		if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
			event.preventDefault();
			if (!open) return show();
			const step = event.key === 'ArrowDown' ? 1 : -1;
			if (count > 0) active = (active + step + count) % count;
		} else if (event.key === 'Enter') {
			// Never the form around it while the list is open.
			if (!open) return;
			event.preventDefault();
			void choose(active);
		} else if (event.key === 'Escape' && open) {
			event.preventDefault();
			event.stopPropagation();
			close();
		}
	}

	/** Keeps the keyboard in view of the option the arrows are on. */
	$effect(() => {
		if (open) document.getElementById(`${id}-${active}`)?.scrollIntoView({ block: 'nearest' });
	});
</script>

<div class="field">
	<label for={id}>{label}</label>
	<input
		{id}
		type="text"
		role="combobox"
		autocomplete="off"
		spellcheck="false"
		enterkeyhint="done"
		aria-expanded={open}
		aria-controls="{id}-list"
		aria-autocomplete="list"
		aria-activedescendant={open && count > 0 ? `${id}-${active}` : undefined}
		aria-invalid={error ? 'true' : undefined}
		aria-describedby={describedBy}
		value={shown}
		onfocus={show}
		onclick={show}
		onblur={close}
		oninput={(event) => {
			open = true;
			query = event.currentTarget.value;
			active = 0;
		}}
		onkeydown={keydown}
	/>
	<!-- Pressing an option keeps the focus in the field (else the list would close under the finger). -->
	<ul
		id="{id}-list"
		role="listbox"
		aria-label={label}
		hidden={!open}
		onmousedown={(event) => event.preventDefault()}
	>
		{#each found as option, index (option.id)}
			<!-- svelte-ignore a11y_click_events_have_key_events (the field has the keyboard) -->
			<li
				id="{id}-{index}"
				role="option"
				aria-selected={index === active}
				onclick={() => choose(index)}
			>
				{option.label}
			</li>
		{/each}
		{#if creatable}
			<!-- svelte-ignore a11y_click_events_have_key_events -->
			<li
				id="{id}-{found.length}"
				role="option"
				class="create"
				aria-selected={active === found.length}
				onclick={() => choose(found.length)}
			>
				{m.picker_create({ name: query.trim() })}
			</li>
		{/if}
		{#if count === 0}<li role="presentation" class="none">{m.picker_none()}</li>{/if}
	</ul>
	{#if error}<p id="{id}-error" class="error">{error}</p>{/if}
	{#if hint}<p id="{id}-hint" class="hint">{hint}</p>{/if}
</div>

<style>
	.field {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		min-width: 0;
		padding-block: var(--space-1);
	}
	label,
	p {
		font-size: var(--text-footnote);
		color: var(--muted);
	}
	input {
		width: 100%;
		min-height: var(--tap);
		padding: 0 var(--space-3);
		border: 1px solid var(--field-border);
		border-radius: var(--radius-control);
		background: var(--surface);
		color: var(--text);
		font-size: var(--input-size);
	}
	input:focus-visible {
		border-color: var(--primary);
		outline-width: 2px;
		outline-offset: 0;
	}
	input[aria-invalid='true'] {
		border-color: var(--danger);
	}
	ul {
		max-height: 16rem;
		overflow-y: auto;
		margin: 0;
		padding: 0;
		border: 1px solid var(--border);
		border-radius: var(--radius-control);
		background: var(--surface);
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		min-height: var(--tap);
		padding: var(--space-2) var(--space-3);
		overflow-wrap: anywhere;
		cursor: pointer;
	}
	li[aria-selected='true'] {
		background: var(--tint);
		color: var(--primary);
	}
	.create {
		color: var(--primary);
		font-weight: 600;
	}
	.none {
		color: var(--muted);
		cursor: default;
	}
	.error {
		color: var(--danger);
	}
</style>
