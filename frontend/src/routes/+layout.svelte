<script lang="ts">
	import '../app.css';
	import { m } from '#lib/paraglide/messages.js';
	import { getLocale } from '#lib/paraglide/runtime.js';

	let { children } = $props();

	$effect(() => {
		document.documentElement.lang = getLocale();
		document.title = m.app_name();
	});
</script>

{@render children()}
