import { describe, expect, it } from 'vitest';
import type { RecoveryKit } from '#lib/api/client.ts';
import { RECOVERY_KEY_MARKER, kitFileName, kitText } from './kit-file.ts';

/** Made up; too short to look like a real key. */
const IDENTITY =
	'# created: 2026-12-28T10:00:00Z\n# public key: age1demo\nAGE-SECRET-KEY-1DEMO-NOT-A-KEY\n';

const kit = (backup: string | null): RecoveryKit => ({
	recovery_code: 'ABCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345-6789',
	backup_identity: backup,
	created_at: '2026-12-28T10:00:00Z',
	instance_name: 'Kalibri Demo',
	public_url: 'https://kalibri.example.org'
});

describe('kitText', () => {
	it('is an age identity file: every line a comment except the private key', () => {
		const text = kitText(kit(IDENTITY));
		const lines = text.trimEnd().split('\n');
		expect(lines.filter((line) => !line.startsWith('#'))).toEqual([
			'AGE-SECRET-KEY-1DEMO-NOT-A-KEY'
		]);
		expect(text.endsWith('AGE-SECRET-KEY-1DEMO-NOT-A-KEY\n')).toBe(true);
		expect(text).toContain('# public key: age1demo');
	});

	it('names the instance and carries the recovery key on its marked line', () => {
		const text = kitText(kit(IDENTITY));
		expect(text).toContain('Kalibri Demo (https://kalibri.example.org)');
		expect(text).toContain(`# ${RECOVERY_KEY_MARKER} ABCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345-6789\n`);
		expect(text.split(RECOVERY_KEY_MARKER)).toHaveLength(2);
		// The three sentences about the backups, and how to use the file for both keys.
		expect(text).toContain('Kalibri speichert jede Nacht eine verschlüsselte Kopie');
		expect(text).toContain(`recover-data-key < ${kitFileName(kit(null))}`);
		expect(text).toContain(
			`restore --replace daily/kalibri-YYYY-MM-DD.dump.age < ${kitFileName(kit(null))}`
		);
	});

	it('says where the backup key is when the kit has none', () => {
		const text = kitText(kit(null));
		expect(
			text
				.trimEnd()
				.split('\n')
				.every((line) => line.startsWith('#'))
		).toBe(true);
		expect(text).toContain('nicht in diesem Kit');
		expect(text).not.toContain('restore --replace');
	});

	it('keeps a name that holds a line break inside a comment', () => {
		const text = kitText({ ...kit(null), instance_name: 'Demo\nAGE-SECRET-KEY-1INJECTED' });
		expect(
			text
				.trimEnd()
				.split('\n')
				.every((line) => line.startsWith('#'))
		).toBe(true);
	});
});

describe('kitFileName', () => {
	it('starts with recovery-kit, which .gitignore covers', () => {
		expect(kitFileName(kit(null))).toMatch(/^recovery-kit-kalibri-\d{4}-\d{2}-\d{2}\.txt$/);
	});
});
