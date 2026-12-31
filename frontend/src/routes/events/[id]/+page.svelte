<script lang="ts">
	import { page } from '$app/state';
	import EventPage from '#lib/events/EventPage.svelte';

	let { data } = $props();

	const id = $derived(page.params.id ?? '');
</script>

{#key id}
	<EventPage me={data.me} {id} />
{/key}
