<script lang="ts">
	import type { Lists } from '#lib/api/client.ts';
	import { today } from '#lib/items/view.ts';
	import PlacePicker from '#lib/lists/PlacePicker.svelte';
	import { m } from '#lib/paraglide/messages.js';
	import { desk } from '#lib/sessions/desk.ts';
	import { Button, DateInput, TextField } from '#lib/ui/index.ts';
	import type { Person } from './model.ts';
	import People from './People.svelte';

	interface Props {
		lists: Lists;
		name: string;
		date: string;
		place: string;
		facility: string;
		people: Person[];
		suggestions: string[];
		lines?: Record<string, number>;
		error: (field: string) => string | undefined;
		onchange: (part: { name?: string; date?: string; people?: Person[] }) => void;
		onplace: (place: string, facility: string) => void;
		reload: () => Promise<void>;
	}

	let {
		lists,
		name,
		date,
		place,
		facility,
		people,
		suggestions,
		lines,
		error,
		onchange,
		onplace,
		reload
	}: Props = $props();

	/** Name, day, place, facility and participants of an event: the same for a new one and an edit. */
</script>

<TextField
	label={m.ev_name()}
	autocomplete="off"
	maxlength={100}
	error={error('name')}
	bind:value={() => name, (value) => onchange({ name: value })}
/>
{#if desk.current}
	<DateInput
		label={m.ses_date()}
		today={today()}
		hint={m.ses_date_hint()}
		error={error('date')}
		bind:value={() => date, (value) => onchange({ date: value })}
	/>
{:else}
	<TextField
		label={m.ses_date()}
		type="date"
		error={error('date')}
		bind:value={() => date, (value) => onchange({ date: value })}
	/>
{/if}
<PlacePicker
	keyboard={desk.current}
	places={lists.places}
	facilities={lists.facilities}
	place={place || null}
	facility={facility || null}
	onpick={(p, f) => onplace(p ?? '', f ?? '')}
	{reload}
/>
{#if place}
	<Button variant="plain" onclick={() => onplace('', '')}>
		{m.items_clear({ label: m.picker_place() })}
	</Button>
{/if}
<People
	{people}
	{suggestions}
	{lines}
	keyboard={desk.current}
	error={(index) => error(`participants[${index}].name`)}
	onchange={(next) => onchange({ people: next })}
/>
