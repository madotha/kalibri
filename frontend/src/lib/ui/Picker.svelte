<script lang="ts">
	import { tick } from 'svelte';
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
		/**
		 * For keyboard entry in a row or table (concept/flows.md 3.2): the list opens on typing (or Alt and arrow down),
		 * so that the arrows can move between fields, Tab takes the match, and the list lies over what follows.
		 */
		keyboard?: boolean;
		/** The label is there for assistive technology only (a table has a column header). */
		hideLabel?: boolean;
	}

	let {
		label,
		options,
		selected,
		onpick,
		oncreate,
		error,
		hint,
		keyboard = false,
		hideLabel = false
	}: Props = $props();

	/**
	 * A field with type-ahead over a list (combobox of WAI-ARIA): arrows and Enter pick, Escape closes, and a name that
	 * is not there is made from the list itself (concept/flows.md 1).
	 */
	const id = $props.id();
	let query = $state('');
	let open = $state(false);
	let active = $state(0);
	let busy = $state(false);
	/** The arrows chose an option: Tab takes it even with nothing typed. */
	let moved = false;
	let input = $state<HTMLInputElement>();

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
		moved = false;
	}

	/** After a pick the field shows it, marked, so that typing replaces it. */
	async function mark() {
		if (!keyboard) return;
		await tick();
		if (document.activeElement === input) input?.select();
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
			void mark();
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
		if (event.key === 'Tab' && keyboard) {
			// The focus moves on; what was typed for is taken along.
			if (open && (query !== '' || moved) && active < found.length) void choose(active);
		} else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
			if (keyboard && !open && !event.altKey) return;
			event.preventDefault();
			moved = open;
			if (!open) return show();
			const step = event.key === 'ArrowDown' ? 1 : -1;
			if (count > 0) active = (active + step + count) % count;
		} else if (event.key === 'Enter') {
			// Never the form around it while the list is open.
			if (!open) return;
			// Ctrl or ⌘ with Enter saves the form, with what was typed for.
			if (keyboard && (event.ctrlKey || event.metaKey)) {
				if (query !== '') void choose(active);
				close();
				return;
			}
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

<div class={['field', keyboard && 'keyboard']}>
	<label for={id} class={{ 'visually-hidden': hideLabel }}>{label}</label>
	<input
		bind:this={input}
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
		onfocus={(event) => (keyboard ? event.currentTarget.select() : show())}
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
		{#each open || !keyboard ? found : [] as option, index (option.id)}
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
	.keyboard {
		position: relative;
	}
	/* Over what follows, so that the rows stay where they are while something is typed. */
	.keyboard ul {
		position: absolute;
		z-index: 2;
		top: 100%;
		left: 0;
		width: max-content;
		min-width: 100%;
		max-width: 28rem;
		box-shadow: var(--shadow);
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
