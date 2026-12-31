<script lang="ts">
	import { m } from '#lib/paraglide/messages.js';
	import { nameKey } from '#lib/lists/name-key.ts';
	import { Button, Picker } from '#lib/ui/index.ts';
	import { newId } from '#lib/sessions/form.ts';
	import type { Person } from './model.ts';
	import { personName } from './view.ts';

	interface Props {
		people: Person[];
		/** Names of earlier events. */
		suggestions: string[];
		/** Session lines per participant ID: who has some cannot be removed. */
		lines?: Record<string, number>;
		error: (index: number) => string | undefined;
		onchange: (people: Person[]) => void;
		keyboard?: boolean;
	}

	let { people, suggestions, lines = {}, error, onchange, keyboard = false }: Props = $props();

	/** The columns of the event in their order; the user is always one of them ("Ich"). */
	const PEOPLE_MAX = 50;
	const taken = $derived(new Set(people.filter((p) => !p.self).map((p) => nameKey(p.name))));
	const options = $derived(
		suggestions.filter((n) => !taken.has(nameKey(n))).map((n) => ({ id: n, label: n }))
	);

	function add(name: string) {
		if (people.length >= PEOPLE_MAX || taken.has(nameKey(name))) return;
		onchange([...people, { key: newId(), id: '', name, self: false }]);
	}
	const move = (index: number) => {
		const next = [...people];
		[next[index - 1], next[index]] = [next[index], next[index - 1]];
		onchange(next);
	};
</script>

<fieldset>
	<legend>{m.ev_participants()}</legend>
	<ol aria-label={m.ev_participants()}>
		{#each people as person, index (person.key)}
			<li>
				<span class="name">{personName(person)}</span>
				{#if index > 0}
					<Button
						variant="plain"
						aria-label={m.ev_move_up({ name: personName(person) })}
						onclick={() => move(index)}
					>
						<span aria-hidden="true">↑</span>
					</Button>
				{/if}
				{#if !person.self}
					<Button
						variant="plain"
						aria-label={m.ev_remove_person({ name: person.name })}
						disabled={(lines[person.id] ?? 0) > 0}
						onclick={() => onchange(people.filter((p) => p.key !== person.key))}
					>
						<span aria-hidden="true">×</span>
					</Button>
				{/if}
				{#if error(index)}<p class="error">{error(index)}</p>{/if}
			</li>
		{/each}
	</ol>
	{#if people.some((p) => !p.self && (lines[p.id] ?? 0) > 0)}
		<p class="hint">{m.ev_person_used()}</p>
	{/if}
	<Picker label={m.ev_add_person()} {keyboard} {options} onpick={add} oncreate={async (n) => n} />
</fieldset>

<style>
	fieldset {
		min-width: 0;
		margin: 0;
		padding: 0;
		border: 0;
	}
	legend {
		padding: 0;
		font-weight: 600;
	}
	ol {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-2);
		min-height: var(--tap);
	}
	.name {
		flex: 1;
		overflow-wrap: anywhere;
	}
	p {
		margin: 0;
		font-size: var(--text-footnote);
	}
	.error {
		flex-basis: 100%;
		color: var(--danger);
	}
	.hint {
		color: var(--muted);
	}
</style>
