<script lang="ts">
	import { untrack } from 'svelte';
	import { api, failureOf, fieldErrors, type Lists } from '#lib/api/client.ts';
	import { failureMessage, fieldMessage } from '#lib/api/messages.ts';
	import { failureHere } from '#lib/ammo/fail.ts';
	import { FormDraft } from '#lib/draft.svelte.ts';
	import { today } from '#lib/items/view.ts';
	import { rappenText } from '#lib/number.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { newId } from '#lib/sessions/form.ts';
	import { Button } from '#lib/ui/index.ts';
	import Details from './Details.svelte';
	import { eventInput, read, type CostValues, type EventValues, type Person } from './model.ts';

	interface Props {
		lists: Lists;
		suggestions: string[];
		userId: string;
		reload: () => Promise<void>;
		oncreated: (id: string) => Promise<void>;
	}

	let { lists, suggestions, userId, reload, oncreated }: Props = $props();

	/** A new event: name, day, place and participants; the rest is on its page. */
	const start = (): EventValues & { client_id: string } => ({
		version: '0',
		name: '',
		date: today(),
		place: '',
		facility: '',
		note: '',
		include: '1',
		people: JSON.stringify([{ key: 'me', id: '', name: '', self: true }]),
		rates: '{}',
		costs: '[]',
		prices: '{}',
		client_id: ''
	});
	const draft = new FormDraft(
		untrack(() => userId),
		'event.new',
		start()
	);
	const values = $derived(draft.values);
	const people = $derived(read<Person[]>(values.people, []));

	let busy = $state(false);
	let message = $state('');
	let errors = $state<Record<string, string>>({});
	const error = (field: string) =>
		errors[field]
			? fieldMessage(field.replace(/^participants\[\d+\]\./, ''), errors[field])
			: undefined;

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (busy) return;
		// The facility's hourly rate brings the "Standmiete" line; its hours are changed on the event's page.
		const rate = lists.facilities.find((f) => f.id === values.facility)?.rate_rappen;
		const costs: CostValues[] =
			rate == null
				? []
				: [
						{
							key: 'rent',
							id: '',
							section: 'service',
							description: m.ev_rent(),
							quantity: '1',
							price: rappenText(rate),
							split: 'by_shots',
							excluded: [],
							amounts: {}
						}
					];
		const built = eventInput({ ...values, costs: JSON.stringify(costs) }, []);
		errors = built.errors;
		message = '';
		if (Object.keys(built.errors).length > 0) {
			message = m.items_check_fields();
			return;
		}
		if (!values.client_id) {
			values.client_id = newId();
			draft.keep();
		}
		busy = true;
		try {
			const made = await api.createEvent({
				...built.input,
				version: null,
				client_id: values.client_id
			});
			draft.saved(start());
			await oncreated(made.id);
		} catch (caught) {
			if (failureOf(caught).kind === 'network') message = m.ses_offline();
			else {
				const failure = await failureHere(caught);
				if (failure) {
					errors = fieldErrors(failure);
					message = failureMessage(failure) || m.items_check_fields();
				}
			}
		} finally {
			busy = false;
		}
	}
</script>

<form onsubmit={submit} novalidate>
	<Details
		{lists}
		name={values.name}
		date={values.date}
		place={values.place}
		facility={values.facility}
		{people}
		{suggestions}
		{error}
		onchange={(part) =>
			Object.assign(draft.values, {
				...(part.name === undefined ? {} : { name: part.name }),
				...(part.date === undefined ? {} : { date: part.date }),
				...(part.people === undefined ? {} : { people: JSON.stringify(part.people) })
			})}
		onplace={(place, facility) => Object.assign(draft.values, { place, facility })}
		{reload}
	/>
	{#if message}<p class="error" role="alert">{message}</p>{/if}
	<div class="bar">
		<Button type="submit" disabled={busy}>{m.ev_create()}</Button>
		{#if draft.changed}
			<Button variant="plain" onclick={() => draft.discard()}>{m.ses_discard()}</Button>
		{/if}
	</div>
</form>
