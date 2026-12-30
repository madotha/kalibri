<script lang="ts">
	import { page } from '$app/state';
	import FormPage from '#lib/sessions/FormPage.svelte';

	let { data } = $props();

	const id = $derived(page.params.id ?? '');
</script>

{#key id}
	<FormPage me={data.me} {id} />
{/key}
