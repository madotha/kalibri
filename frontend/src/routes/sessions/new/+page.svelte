<script lang="ts">
	import FormPage from '#lib/sessions/FormPage.svelte';

	let { data } = $props();
</script>

<FormPage me={data.me} id={null} />
