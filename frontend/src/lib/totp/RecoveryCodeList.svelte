<script lang="ts">
	import { m } from '#lib/paraglide/messages.js';
	import { canCopy } from '#lib/secure-context.ts';
	import { Button } from '#lib/ui/index.ts';

	interface Props {
		/** The recovery codes as the server showed them, once. Kept in memory only. */
		codes: string[];
		/** The user has seen (and kept) them. */
		ondone: () => void;
	}

	let { codes, ondone }: Props = $props();
	let copied = $state('');

	async function copy() {
		copied = '';
		try {
			await navigator.clipboard.writeText(codes.join('\n'));
			copied = m.totp_copied();
		} catch {
			// No clipboard (permission, old browser): the codes are on screen to copy by hand.
		}
	}
</script>

<h2 class="title">{m.totp_codes_title()}</h2>
<p class="intro">{m.totp_codes_intro()}</p>
<ol class="codes card" aria-label={m.totp_codes_title()}>
	{#each codes as recovery (recovery)}<li><code>{recovery}</code></li>{/each}
</ol>
<!-- Without a clipboard (plain http:// at a private address) the codes are copied by hand. -->
{#if canCopy()}
	<div class="copy">
		<Button variant="tinted" onclick={copy}>{m.totp_codes_copy()}</Button>
		<span role="status">{copied}</span>
	</div>
{/if}
<Button size="large" onclick={ondone}>{m.totp_codes_done()}</Button>

<style>
	.title {
		margin-top: var(--space-5);
		font-size: var(--text-title);
	}
	.intro {
		margin-block: var(--space-2);
		color: var(--muted);
	}
	.codes {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(10rem, 1fr));
		gap: var(--space-2) var(--space-4);
		margin: var(--space-4) 0;
		padding-left: var(--space-6);
	}
	.codes code {
		font-size: var(--input-size);
		overflow-wrap: anywhere;
	}
	.copy {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		margin-block: var(--space-2) var(--space-4);
		font-size: var(--text-footnote);
		color: var(--muted);
	}
</style>
