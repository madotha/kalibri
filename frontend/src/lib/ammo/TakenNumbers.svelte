<script lang="ts">
	import { resolve } from '$app/paths';
	import type { TakenNumber } from '#lib/api/client.ts';
	import { m } from '#lib/paraglide/messages.js';

	/** `box_number_taken`: the numbers, each with the box that has it (none when that was deleted for good). */
	let { taken, lead }: { taken: TakenNumber[]; lead: string } = $props();
</script>

<div class="warning" role="alert">
	<p>{lead}</p>
	<ul>
		{#each taken as number (number.box_no)}
			<li>
				{#if number.box_id}
					<a class="link" href={resolve('/ammo/boxes/[id]', { id: number.box_id })}>
						{m.ammo_taken_box({ number: `#${number.box_no}` })}
					</a>
				{:else}
					{m.ammo_taken_gone({ number: `#${number.box_no}` })}
				{/if}
			</li>
		{/each}
	</ul>
</div>
