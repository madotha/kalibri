import { beforeEach, describe, expect, it, vi } from 'vitest';
import { dropDraft, dropDrafts, readDraft, storable, writeDraft } from './draft.ts';

const entries = new Map<string, string>();
const storage = {
	get length() {
		return entries.size;
	},
	key: (index: number) => [...entries.keys()][index] ?? null,
	getItem: (key: string) => entries.get(key) ?? null,
	setItem: (key: string, value: string) => void entries.set(key, value),
	removeItem: (key: string) => void entries.delete(key)
};

const empty = { instance_name: '', default_language: 'de' };

beforeEach(() => {
	entries.clear();
	vi.stubGlobal('localStorage', storage);
});

describe('drafts', () => {
	it('belong to one user and one form', () => {
		expect(writeDraft('mia', 'setup', { instance_name: 'Kalibri Muster' })).toBe(true);
		expect(readDraft('mia', 'setup', empty)).toEqual({
			instance_name: 'Kalibri Muster',
			default_language: 'de'
		});
		expect(readDraft('mia', 'other', empty)).toBeNull();
		expect(readDraft('tom', 'setup', empty)).toBeNull();
		dropDraft('mia', 'setup');
		expect(entries.size).toBe(0);
	});

	it('never keep a password, whatever the form hands over', () => {
		writeDraft('mia', 'password', {
			new_username: 'mia',
			current_password: 'correct horse battery',
			new_password: 'a new long passphrase',
			repeatPassword: 'a new long passphrase'
		});
		const stored = [...entries.values()].join('');
		expect(stored).not.toContain('horse');
		expect(stored).not.toContain('passphrase');
		expect(readDraft('mia', 'password', { new_username: '', new_password: '' })).toEqual({
			new_username: 'mia',
			new_password: ''
		});
		// Also not one that was stored some other way.
		entries.set('kalibri.draft.mia.password', '{"new_password":"planted"}');
		expect(readDraft('mia', 'password', { new_password: '' })).toEqual({ new_password: '' });
		expect(storable({ password: 'x', count: 3, name: 'a' })).toEqual({ name: 'a' });
	});

	it('never keep a class A value: serial number, notes, lender, buyer, remark', () => {
		writeDraft('mia', 'item.new', {
			model: 'Demo P1',
			serial_number: 'DEMO-4711',
			notes: 'private note',
			lender: 'Demo Lender',
			buyer: 'Demo Buyer',
			remark: 'Demo remark',
			disposal_buyer: 'Demo Buyer 2',
			disposal_note: 'Demo remark 2'
		});
		const stored = [...entries.values()].join('');
		for (const secret of ['DEMO-4711', 'private', 'Lender', 'Buyer', 'remark']) {
			expect(stored).not.toContain(secret);
		}
		expect(JSON.parse(stored)).toEqual({ model: 'Demo P1' });
		// Not even one planted by something else comes back.
		entries.set(
			'kalibri.draft.mia.item.new',
			'{"model":"x","serial_number":"DEMO-1","lender":"y"}'
		);
		expect(readDraft('mia', 'item.new', { model: '', serial_number: '', lender: '' })).toEqual({
			model: 'x',
			serial_number: '',
			lender: ''
		});
	});

	it("signing out clears all, signing in another account's", () => {
		entries.set('PARAGLIDE_LOCALE', 'de');
		writeDraft('mia', 'setup', { instance_name: 'a' });
		writeDraft('mia', 'password', { new_username: 'b' });
		writeDraft('tom', 'setup', { instance_name: 'c' });
		dropDrafts('mia');
		expect(readDraft('tom', 'setup', empty)).toBeNull();
		expect(readDraft('mia', 'password', { new_username: '' })).toEqual({ new_username: 'b' });
		dropDrafts();
		expect([...entries.keys()]).toEqual(['PARAGLIDE_LOCALE']);
	});

	it('a broken or missing store is no draft, never an error', () => {
		entries.set('kalibri.draft.mia.setup', '{"instance_name":1');
		expect(readDraft('mia', 'setup', empty)).toBeNull();
		entries.set('kalibri.draft.mia.setup', '{"instance_name":1,"unknown":"x"}');
		expect(readDraft('mia', 'setup', empty)).toEqual(empty);
		vi.stubGlobal('localStorage', undefined);
		expect(writeDraft('mia', 'setup', { instance_name: 'a' })).toBe(false);
		expect(readDraft('mia', 'setup', empty)).toBeNull();
		expect(() => dropDrafts()).not.toThrow();
	});
});
