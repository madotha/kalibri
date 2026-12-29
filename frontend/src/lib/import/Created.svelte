<script lang="ts">
	import type { ImportBatch } from '#lib/api/client.ts';
	import { m } from '#lib/paraglide/messages.js';
	import { formatCount } from '#lib/number.ts';

	/** What a batch created, in one line. */
	let { batch }: { batch: ImportBatch } = $props();

	const parts = $derived.by(() => {
		const made = batch.summary.created;
		return (
			[
				[made.items, m.imp_made_items],
				[made.ammo_boxes, m.imp_made_boxes],
				[made.ammo_types, m.imp_made_types],
				[made.purchases, m.imp_made_purchases],
				[made.ammo_movements, m.imp_made_movements],
				[made.categories, m.imp_made_categories],
				[made.subcategories, m.imp_made_subcategories],
				[made.manufacturers, m.imp_made_manufacturers],
				[made.calibres, m.imp_made_calibres],
				[made.calibre_aliases, m.imp_made_aliases],
				[made.vendors, m.imp_made_vendors]
			] as const
		)
			.filter(([count]) => count > 0)
			.map(([count, text]) => text({ count: formatCount(count) }));
	});
</script>

<p class="imp-muted">{parts.join(' · ')}</p>
