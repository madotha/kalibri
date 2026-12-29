import { describe, expect, it } from 'vitest';
import { m } from '#lib/paraglide/messages.js';
import { failureMessage, fieldMessage, oidcErrorMessage } from './messages.ts';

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

	it('the item fields say what is wrong, and how long a text may be', () => {
		expect(fieldMessage('label', 'taken')).toBe(m.field_label_taken());
		expect(fieldMessage('paid_price_rappen', 'invalid')).toBe(m.field_money_invalid());
		expect(fieldMessage('disposal_kind', 'invalid')).toBe(m.field_disposal_returned());
		expect(fieldMessage('description', 'too_long')).toBe(m.field_text_too_long_max({ max: 2000 }));
		expect(fieldMessage('serial_number', 'too_long')).toBe(m.field_text_too_long_max({ max: 100 }));
		// Fields of other forms keep their sentences.
		expect(fieldMessage('kind', 'invalid')).toBe(m.field_invalid());
		expect(fieldMessage('instance_name', 'too_long')).toBe(m.field_name_too_long());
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

	it('single sign-on and break-glass have their sentences', () => {
		const problem = (code: string) =>
			failureMessage({ kind: 'problem', status: 409, code, requestId: null });
		expect(problem('password_login_disabled')).toBe(m.error_password_login_disabled());
		expect(problem('oidc_not_configured')).toBe(m.error_oidc_not_configured());
		expect(problem('no_linked_identity')).toBe(m.error_no_linked_identity());
		expect(problem('last_sign_in_method')).toBe(m.error_last_sign_in_method());
		expect(problem('no_break_glass_admin')).toBe(m.error_no_break_glass_admin());
		expect(
			failureMessage({ kind: 'retry', status: 503, code: 'oidc_unavailable', seconds: null })
		).toBe(m.error_oidc_unavailable());
		const pairs: [string, string][] = [
			['denied', m.oidc_error_denied()],
			['not_linked', m.oidc_error_not_linked()],
			['already_linked', m.oidc_error_already_linked()],
			['unavailable', m.error_oidc_unavailable()],
			['signed_out', m.oidc_error_signed_out()],
			['invalid_state', m.oidc_error_invalid_state()],
			['other_identity', m.oidc_error_other_identity()],
			['failed', m.oidc_error_failed()],
			['something_new', m.oidc_error_failed()]
		];
		for (const [code, sentence] of pairs) expect(oidcErrorMessage(code), code).toBe(sentence);
	});

	it('an address Kalibri is not set up for names the setting, not "something went wrong"', () => {
		const sentence = failureMessage({
			kind: 'problem',
			status: 403,
			code: 'cross_site',
			requestId: null
		});
		expect(sentence).toBe(m.error_cross_site());
		expect(sentence).toContain('PUBLIC_URL');
		expect(sentence).not.toBe(m.error_unknown());
	});

	it('the data key and the recovery kit have their sentences', () => {
		const problem = (code: string) =>
			failureMessage({ kind: 'problem', status: 409, code, requestId: null });
		expect(problem('data_key_unavailable')).toBe(m.error_data_key_unavailable());
		expect(problem('recovery_kit_missing')).toBe(m.error_recovery_kit_missing());
		expect(problem('recovery_kit_unconfirmed')).toBe(m.error_recovery_kit_unconfirmed());
	});

	it('invitations and the user administration have their sentences', () => {
		const problem = (code: string) =>
			failureMessage({ kind: 'problem', status: 409, code, requestId: null });
		expect(problem('invitation_invalid')).toBe(m.error_invitation_invalid());
		expect(problem('too_many_open_invitations')).toBe(m.error_too_many_open_invitations());
		expect(problem('own_account')).toBe(m.error_own_account());
		expect(problem('last_admin')).toBe(m.error_last_admin());
		expect(problem('user_disabled')).toBe(m.error_user_disabled());
		expect(problem('target_is_admin')).toBe(m.error_target_is_admin());
		expect(problem('single_sign_on_only')).toBe(m.error_single_sign_on_only());
		expect(oidcErrorMessage('invitation_invalid')).toBe(m.error_invitation_invalid());
		expect(oidcErrorMessage('username_taken')).toBe(m.oidc_error_username_taken());
		const pairs: [string, string, string][] = [
			['username', 'required', m.field_required()],
			['username', 'invalid', m.field_username_invalid()],
			['username', 'reserved', m.field_username_reserved()],
			['username', 'taken', m.field_username_taken()],
			['display_name', 'too_long', m.field_name_too_long()],
			['display_name', 'invalid', m.field_text_invalid()],
			['note', 'too_long', m.field_name_too_long()],
			['note', 'invalid', m.field_text_invalid()],
			['password', 'too_short', m.field_password_too_short()],
			['repeat', 'mismatch', m.field_password_mismatch()]
		];
		for (const [field, code, sentence] of pairs) {
			expect(fieldMessage(field, code), `${field}:${code}`).toBe(sentence);
		}
	});
});
