import { describe, expect, it } from 'vitest';
import { m } from '#lib/paraglide/messages.js';
import { failureMessage, fieldMessage } from './messages.ts';

describe('messages', () => {
	it('every code the password change and the wizard send has its own sentence', () => {
		const pairs: [string, string, string][] = [
			['current_password', 'incorrect', m.field_current_password_incorrect()],
			['new_password', 'too_short', m.field_password_too_short()],
			['new_password', 'too_long', m.field_password_too_long()],
			['new_password', 'too_common', m.field_password_too_common()],
			['new_password', 'same_as_username', m.field_password_same_as_username()],
			['new_password', 'unchanged', m.field_new_password_unchanged()],
			['new_username', 'invalid', m.field_username_invalid()],
			['new_username', 'taken', m.field_username_taken()],
			['new_username', 'not_allowed', m.field_username_not_allowed()],
			['instance_name', 'required', m.field_required()],
			['instance_name', 'too_long', m.field_name_too_long()],
			['instance_name', 'invalid', m.field_text_invalid()],
			['default_language', 'unsupported', m.field_language_unsupported()],
			['password', 'incorrect', m.field_password_incorrect()],
			['code', 'incorrect', m.field_code_incorrect()],
			['code', 'locked', m.field_code_locked()],
			['code', 'required', m.field_required()]
		];
		for (const [field, code, sentence] of pairs) {
			expect(fieldMessage(field, code), `${field}:${code}`).toBe(sentence);
		}
		expect(fieldMessage('anything', 'new_code')).toBe(m.field_invalid());
	});

	it('a password change that is due has its sentence, field errors none of their own', () => {
		expect(failureMessage({ kind: 'password_change_required' })).toBe(
			m.error_password_change_required()
		);
		expect(failureMessage({ kind: 'validation', errors: [] })).toBe('');
	});

	it('the second factor and its sign-in step have their sentences', () => {
		expect(failureMessage({ kind: 'second_factor_required' })).toBe(
			m.error_second_factor_required()
		);
		expect(failureMessage({ kind: 'step_up_required' })).toBe(m.error_step_up_required());
		const signedOut = (code: string) => failureMessage({ kind: 'unauthorized', code });
		expect(signedOut('totp_attempts_used_up')).toBe(m.error_totp_attempts_used_up());
		expect(signedOut('totp_reset')).toBe(m.error_totp_reset());
		expect(signedOut('unauthorized')).toBe(m.error_signed_out());
		const problem = (code: string) =>
			failureMessage({ kind: 'problem', status: 409, code, requestId: null });
		expect(problem('totp_already_enabled')).toBe(m.error_totp_already_enabled());
		expect(problem('totp_not_enabled')).toBe(m.error_totp_not_enabled());
		expect(problem('totp_not_started')).toBe(m.error_totp_not_started());
	});
});
