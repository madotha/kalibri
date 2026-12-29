<script lang="ts">
	import { resolve } from '$app/paths';
	import type { AmmoBox } from '#lib/api/client.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { remainingOf } from './view.ts';

	/** Boxes as rows: number, rounds left, and the marks "angebrochen", "älteste" and "leer". */
	let { boxes, oldest }: { boxes: AmmoBox[]; oldest: Set<string> } = $props();
</script>

<ul class="card rows">
	{#each boxes as box (box.id)}
		<li>
			<a
				class={['row', box.state === 'empty' && 'empty-box']}
				href={resolve('/ammo/boxes/[id]', { id: box.id })}
			>
				<span class="no">#{box.box_no}</span>
				<span class="main">{remainingOf(box)}</span>
				{#if box.state === 'open'}<span class="badge">{m.ammo_open()}</span>{/if}
				{#if oldest.has(box.id)}<span class="badge">{m.ammo_oldest()}</span>{/if}
				{#if box.state === 'empty'}<span class="badge">{m.ammo_empty_box()}</span>{/if}
			</a>
		</li>
	{/each}
</ul>
