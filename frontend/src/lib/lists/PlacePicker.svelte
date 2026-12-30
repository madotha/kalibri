<script lang="ts">
	import { api, failureOf, fieldErrors, type Facility, type Place } from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { Picker } from '#lib/ui/index.ts';
	import { facilitiesOf, pickable } from './view.ts';

	interface Props {
		places: Place[];
		facilities: Facility[];
		/** The picked place and facility. */
		place: string | null;
		facility: string | null;
		/** A new place or facility was picked; another place takes the facility away. */
		onpick: (place: string | null, facility: string | null) => void;
		/** Loads the lists again, after an entry was made. */
		reload: () => Promise<void>;
		/** See Picker: for keyboard entry in a row. */
		keyboard?: boolean;
	}

	let { places, facilities, place, facility, onpick, reload, keyboard = false }: Props = $props();

	/**
	 * Ort and Anlage with type-ahead and "Neu anlegen" (M2.1), for the session and event forms: the facility is one of
	 * the picked place, so it is offered once a place is picked.
	 */
	let failed = $state<{ of: 'place' | 'facility'; text: string } | null>(null);

	async function make(
		of: 'place' | 'facility',
		create: () => Promise<{ id: string }>
	): Promise<string | null> {
		failed = null;
		try {
			const made = await create();
			await reload();
			return made.id;
		} catch (caught) {
			const failure = failureOf(caught);
			const rejected = fieldErrors(failure).name;
			failed = {
				of,
				text: rejected ? fieldMessage('name', rejected) : failureMessage(failure)
			};
			return null;
		}
	}
</script>

<Picker
	label={m.picker_place()}
	{keyboard}
	options={pickable(places, place)}
	selected={place ?? undefined}
	onpick={(picked) => onpick(picked, picked === place ? facility : null)}
	oncreate={(name) => make('place', () => api.createPlace({ name }))}
	error={failed?.of === 'place' ? failed.text : undefined}
/>
{#if place}
	{#key place}
		<Picker
			label={m.picker_facility()}
			{keyboard}
			options={pickable(facilitiesOf(facilities, place), facility)}
			selected={facility ?? undefined}
			onpick={(picked) => onpick(place, picked)}
			oncreate={(name) => make('facility', () => api.createFacility({ place_id: place, name }))}
			error={failed?.of === 'facility' ? failed.text : undefined}
		/>
	{/key}
{/if}
