<script lang="ts">
	/** The hummingbird of docs/logo-*.svg, in the theme's colours. Decorative: the name stands beside it. */
	let { size = 64 }: { size?: number } = $props();
</script>

<svg viewBox="0 0 64 64" width={size} height={size} aria-hidden="true">
	<path class="wing" d="M33 30C29 17 19 8 5 5C7 18 16 29 29 35Z" />
	<path
		class="body"
		d="M46.6 16.2L62 13L48.6 21.6A8 8 0 0 1 48.8 26C47.5 38 37 46 24 49L9 59L13.5 46C17 34 24 24 33.5 18.5A8 8 0 0 1 46.6 16.2Z"
	/>
	<path
		class="throat"
		d="M34.5 27.5C39 30.5 44 30 48.3 27.5C47 34 42.5 39.5 36 43C37.5 38 37 32.5 34.5 27.5Z"
	/>
	<circle class="eye" cx="41.5" cy="20" r="1.8" />
</svg>

<style>
	.wing {
		fill: var(--wing);
	}
	.body {
		fill: var(--primary);
	}
	.throat {
		fill: var(--brass);
	}
	.eye {
		fill: var(--eye);
	}
</style>
