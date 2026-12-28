import type { RecoveryKit } from '#lib/api/client.ts';
import { dayOf, formatDate } from '#lib/number.ts';
import { m } from '#lib/paraglide/messages.js';

/**
 * The recovery kit as one text file (concept/security-and-privacy.md 3.3), built in the browser from the answer that
 * made it; never stored. Every line is an age comment (`# …`) except the backup private key itself, so the whole file
 * is a valid age identity file: `kalibri-backup restore` takes it on standard input as it is. The recovery key stands
 * on the line `# kalibri-recovery-key: …`, which `kalibri admin recover-data-key` finds in the same file.
 */

/** The marker `kalibri admin recover-data-key` looks for; the same in every language. */
export const RECOVERY_KEY_MARKER = 'kalibri-recovery-key:';

export const RECOVER_COMMAND =
	'docker compose exec -T app /app/kalibri admin recover-data-key < {file}';
export const RESTORE_COMMAND =
	'docker compose run --rm -T backup restore --replace daily/kalibri-YYYY-MM-DD.dump.age < {file}';
export const DELETE_COMMAND = 'sudo rm secrets/backup_identity';

/** `recovery-kit-kalibri-<day>.txt`: the repository's .gitignore keeps `recovery-kit*` out of any commit. */
export function kitFileName(kit: RecoveryKit): string {
	return `recovery-kit-kalibri-${dayOf(kit.created_at)}.txt`;
}

const comment = (text: string) => (text === '' ? '#' : `# ${text}`);

export function kitText(kit: RecoveryKit): string {
	const file = kitFileName(kit);
	const lines = [
		m.recovery_kit_file_title(),
		m.recovery_kit_file_instance({ name: kit.instance_name, url: kit.public_url }),
		m.recovery_kit_file_created({ date: formatDate(dayOf(kit.created_at)) }),
		'',
		m.recovery_kit_file_keep(),
		m.recovery_kit_loss(),
		'',
		`1. ${m.recovery_kit_code_label()}`,
		`${RECOVERY_KEY_MARKER} ${kit.recovery_code}`,
		m.recovery_kit_file_code_use({ command: RECOVER_COMMAND.replace('{file}', file) }),
		'',
		`2. ${m.recovery_kit_backup_label()}`
	];
	if (kit.backup_identity) {
		lines.push(
			m.recovery_kit_backups(),
			m.recovery_kit_file_backup_use({ command: RESTORE_COMMAND.replace('{file}', file) }),
			''
		);
	} else {
		lines.push(m.recovery_kit_no_backup_key());
	}
	// A text that holds a line break would end the comment: each of its lines is a comment of its own.
	const text = lines
		.flatMap((line) => line.split('\n'))
		.map(comment)
		.join('\n');
	const identity = kit.backup_identity ? kit.backup_identity.replace(/\n*$/, '\n') : '';
	return `${text}\n${identity}`;
}
