<script lang="ts">
	import { m } from '#lib/paraglide/messages.js';
	import { LanguageSwitch, Logo } from '#lib/ui/index.ts';
</script>

<main class="page">
	<div class="start">
		<Logo size={96} />
		<h1 class="page-title">{m.app_name()}</h1>
		<p>{m.home_intro()}</p>
	</div>
	<LanguageSwitch />
</main>

<style>
	.start {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-3);
		text-align: center;
	}
	p {
		color: var(--muted);
	}
</style>
