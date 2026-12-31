<script lang="ts">
	import { page } from '$app/state';
	import ShotsPage from '#lib/events/ShotsPage.svelte';

	let { data } = $props();

	const id = $derived(page.params.id ?? '');
	const session = $derived(page.url.searchParams.get('session'));
</script>

{#key `${id}/${session}`}
	<ShotsPage me={data.me} {id} {session} />
{/key}
