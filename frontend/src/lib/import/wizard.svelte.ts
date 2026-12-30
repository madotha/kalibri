/**
 * The state of one import (concept/flows.md 6, M1.13). The file lives on the server for the session (30 minutes after
 * its last use); the choices live here and go with every preview and with the commit. Only the column mapping is kept
 * on the device (plan.ts `storedMapping`, through draft.ts): it holds no cell of the file, so the same file uploaded
 * again starts where it was. List values and descriptions come from the file and stay in memory.
 */
import { goto } from '$app/navigation';
import { resolve } from '$app/paths';
import {
	api,
	failureOf,
	type AmmoPreview,
	type AmmoType,
	type Item,
	redirectFor,
	type Failure,
	type ImportBatch,
	type ImportPreview,
	type ListValue,
	type Lists,
	type UploadInfo,
	type WeaponChoice,
	type WeaponPreview
} from '#lib/api/client.ts';
import { dropDraft, readDraft, writeDraft } from '#lib/draft.ts';
import { m } from '#lib/paraglide/messages.js';
import { withStepUp } from '#lib/step-up.svelte.ts';
import { importMessage, planMessages } from './messages.ts';
import {
	buildPlan,
	collectDefaults,
	collectDuplicates,
	collectMatching,
	decide,
	noMatching,
	restoredMapping,
	storedMapping,
	withListChoice,
	type BoxChoices,
	type DuplicateGroup,
	type ListChoices,
	type Matching,
	type RowDecision,
	type SheetState
} from './plan.ts';

export type Step =
	'file' | 'sheets' | 'columns' | 'lists' | 'products' | 'matching' | 'preview' | 'result';

const DRAFT = 'import';
/** The largest file the server takes (10 MiB); a larger one is not even sent. */
export const FILE_MAX = 10 * 1024 * 1024;

/** The file's bytes in base64, read by the browser. */
function base64Of(file: Blob): Promise<string> {
	return new Promise((done, failed) => {
		const reader = new FileReader();
		reader.onload = () => done(String(reader.result).replace(/^data:[^,]*,/, ''));
		reader.onerror = () => failed(reader.error);
		reader.readAsDataURL(file);
	});
}

export class Wizard {
	step = $state<Step>('file');
	info = $state<UploadInfo | null>(null);
	sheets = $state<SheetState[]>([]);
	choices = $state.raw<ListChoices>({});
	boxes = $state.raw<BoxChoices>({});
	/** The choices for the weapons and ammunition of usage rows. */
	matching = $state.raw<Matching>(noMatching());
	/** The first proposal per weapon and ammunition, kept once chosen for. */
	proposed = $state.raw<{
		weapons: Record<string, WeaponPreview>;
		ammo: Record<string, AmmoPreview>;
	}>({ weapons: {}, ammo: {} });
	/** The weapons and products of the inventory to map to (loaded for usage rows). */
	weapons = $state.raw<Item[]>([]);
	products = $state.raw<AmmoType[]>([]);
	preview = $state.raw<ImportPreview | null>(null);
	defaults = $state.raw<Record<string, ListValue>>({});
	groups = $state.raw<DuplicateGroup[]>([]);
	lists = $state.raw<Lists | null>(null);
	batch = $state.raw<ImportBatch | null>(null);
	/** An upload, a preview or the commit is under way. */
	busy = $state(false);
	/** The preview on screen is not the one of the choices as they are (a newer one failed or is under way). */
	stale = $state(false);
	message = $state('');
	/** Said once on the file step, e.g. that the upload expired. */
	notice = $state('');
	/** The mapping of this kind of file was taken over from last time. */
	restored = $state(false);

	readonly #user: string;
	#sequence = 0;

	constructor(user: () => string) {
		this.#user = user();
	}

	/** Uploads a file; true when it is there. */
	async upload(file: File): Promise<boolean> {
		this.message = '';
		this.notice = '';
		if (file.size > FILE_MAX) {
			this.message = m.imp_file_too_large();
			return false;
		}
		this.busy = true;
		try {
			const content = await base64Of(file);
			const info = await withStepUp(() => api.uploadImport({ file_name: file.name, content }));
			const stored = readDraft(this.#user, DRAFT, { mapping: '' });
			const { sheets, restored } = restoredMapping(info, stored?.mapping ?? '');
			this.#reset();
			this.info = info;
			this.sheets = sheets;
			this.restored = restored;
			this.step = 'sheets';
			return true;
		} catch (caught) {
			await this.#failed(failureOf(caught));
			return false;
		} finally {
			this.busy = false;
		}
	}

	/** Keeps the column mapping on the device. */
	remember() {
		if (this.info) {
			writeDraft(this.#user, DRAFT, { mapping: storedMapping(this.info, this.sheets) });
		}
	}

	/** Makes the preview of the choices; the latest call wins. True when it is on screen. */
	async refresh(): Promise<boolean> {
		const info = this.info;
		if (!info) return false;
		const sequence = ++this.#sequence;
		const plan = buildPlan(this.sheets, this.choices, this.boxes, this.matching);
		this.busy = true;
		this.stale = true;
		this.message = '';
		try {
			const preview = await withStepUp(() => api.previewImport(info.id, plan));
			if (sequence !== this.#sequence) return false;
			this.preview = preview;
			this.defaults = collectDefaults(this.defaults, preview, this.choices);
			this.groups = collectDuplicates(this.groups, preview);
			this.proposed = collectMatching(this.proposed, preview, this.matching);
			this.stale = false;
			return true;
		} catch (caught) {
			if (sequence === this.#sequence) await this.#failed(failureOf(caught));
			return false;
		} finally {
			if (sequence === this.#sequence) this.busy = false;
		}
	}

	/** The entries of the inventory, to choose from instead of creating one. */
	async loadLists() {
		try {
			this.lists = await api.lists();
		} catch (caught) {
			await this.#failed(failureOf(caught));
		}
	}

	/** The weapons and products of the inventory, to map usage rows to. */
	async loadInventory() {
		try {
			const [weapons, products] = await Promise.all([
				api.items({ kind: 'shooting', status: 'all' }),
				api.ammoTypes()
			]);
			this.weapons = weapons.items;
			this.products = products;
		} catch (caught) {
			await this.#failed(failureOf(caught));
		}
	}

	/** What becomes of a weapon of usage rows; null: as proposed. */
	chooseWeapon(key: string, choice: Omit<WeaponChoice, 'key'> | null) {
		const weapons = { ...this.matching.weapons };
		if (choice) weapons[key] = { key, ...choice };
		else delete weapons[key];
		this.matching = { ...this.matching, weapons };
		void this.refresh();
	}

	/** The product an ammunition of usage rows names: an ID, `foreign` (kept as text) or null (as proposed). */
	chooseAmmo(key: string, product: string | 'foreign' | null) {
		const ammo = { ...this.matching.ammo };
		if (product === null) delete ammo[key];
		else ammo[key] = { key, ammo_type_id: product === 'foreign' ? null : product };
		this.matching = { ...this.matching, ammo };
		void this.refresh();
	}

	choose(value: ListValue, patch: Parameters<typeof withListChoice>[2], replace = false) {
		this.choices = withListChoice(this.choices, value, patch, replace);
		void this.refresh();
	}

	decide(sheet: number, row: number, decision: RowDecision) {
		this.boxes = decide(this.sheets, this.boxes, sheet, row, decision);
		void this.refresh();
	}

	/** Rows of one product get another description (split off), or their own again. */
	describe(rows: { sheet: number; row: number }[], description: string) {
		let boxes = this.boxes;
		for (const at of rows) {
			boxes = decide(this.sheets, boxes, at.sheet, at.row, {
				action: description.trim() ? 'move' : 'keep',
				description
			});
		}
		this.boxes = boxes;
		void this.refresh();
	}

	/** Leaves a row out or takes it back (`again`: a row imported before is imported once more). */
	include(sheet: number, row: number, include: boolean, again = false) {
		const state = this.sheets.find((s) => s.sheet === sheet);
		if (!state) return;
		if (again) {
			state.again = state.again.filter((r) => r !== row);
			if (include) state.again.push(row);
		} else {
			state.excluded = state.excluded.filter((r) => r !== row);
			if (!include) state.excluded.push(row);
		}
		void this.refresh();
	}

	async commit() {
		const info = this.info;
		if (!info || this.busy || this.stale) return;
		this.busy = true;
		this.message = '';
		const plan = buildPlan(this.sheets, this.choices, this.boxes, this.matching);
		try {
			const batch = await withStepUp(() => api.commitImport(info.id, plan));
			dropDraft(this.#user, DRAFT);
			this.#reset();
			this.batch = batch;
			this.step = 'result';
		} catch (caught) {
			const failure = failureOf(caught);
			await this.#failed(failure);
			// Something changed since the preview (a number given, an entry renamed): show how it is now.
			if (failure.kind === 'validation' && this.info) {
				const said = this.message;
				await this.refresh();
				this.message = said;
			}
		} finally {
			this.busy = false;
		}
	}

	/** Gives up: the server forgets the file now. */
	async cancel() {
		this.discard();
		this.message = '';
		this.step = 'file';
	}

	/** Wipes the upload on the server, when there is one; it would go by itself after 30 minutes. */
	discard() {
		const info = this.info;
		this.#reset();
		if (info) void api.discardImport(info.id).catch(() => {});
	}

	#reset() {
		this.#sequence++;
		this.info = null;
		this.sheets = [];
		this.choices = {};
		this.boxes = {};
		this.matching = noMatching();
		this.proposed = { weapons: {}, ammo: {} };
		this.preview = null;
		this.defaults = {};
		this.groups = [];
		this.batch = null;
		this.stale = false;
		this.busy = false;
		this.restored = false;
	}

	async #failed(failure: Failure) {
		const to = redirectFor(failure);
		if (to) {
			await goto(resolve(to), { invalidateAll: true });
			return;
		}
		// Cancelled the confirmation: nothing to say.
		if (failure.kind === 'step_up_required') return;
		if (failure.kind === 'problem' && failure.code === 'not_found' && this.info) {
			this.#reset();
			this.step = 'file';
			this.notice = m.imp_expired();
			return;
		}
		this.message =
			failure.kind === 'validation' ? planMessages(failure.errors) : importMessage(failure);
	}
}
