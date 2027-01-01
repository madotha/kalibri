import { m } from '#lib/paraglide/messages.js';

/**
 * The name of an audit action (the stable strings of `backend/crates/kalibri/src/db/audit.rs`) for the screen. A test
 * checks that every action of the server has one; an unknown one (a newer server) shows its string.
 */
const LABELS: Record<string, () => string> = {
	login_succeeded: m.audit_action_login_succeeded,
	login_failed: m.audit_action_login_failed,
	login_paused: m.audit_action_login_paused,
	logout: m.audit_action_logout,
	session_revoked: m.audit_action_session_revoked,
	other_sessions_revoked: m.audit_action_other_sessions_revoked,
	auth_rate_limited: m.audit_action_auth_rate_limited,
	auth_refused_paused: m.audit_action_auth_refused_paused,
	first_run_admin_created: m.audit_action_first_run_admin_created,
	password_changed: m.audit_action_password_changed,
	password_change_failed: m.audit_action_password_change_failed,
	password_reset: m.audit_action_password_reset,
	username_changed: m.audit_action_username_changed,
	session_ended: m.audit_action_session_ended,
	instance_settings_changed: m.audit_action_instance_settings_changed,
	setup_completed: m.audit_action_setup_completed,
	login_totp_required: m.audit_action_login_totp_required,
	totp_failed: m.audit_action_totp_failed,
	totp_locked: m.audit_action_totp_locked,
	totp_enabled: m.audit_action_totp_enabled,
	totp_disabled: m.audit_action_totp_disabled,
	totp_recovery_codes_renewed: m.audit_action_totp_recovery_codes_renewed,
	totp_reset: m.audit_action_totp_reset,
	password_check_failed: m.audit_action_password_check_failed,
	step_up: m.audit_action_step_up,
	oidc_login_failed: m.audit_action_oidc_login_failed,
	oidc_linked: m.audit_action_oidc_linked,
	oidc_unlinked: m.audit_action_oidc_unlinked,
	password_login_changed: m.audit_action_password_login_changed,
	password_login_refused: m.audit_action_password_login_refused,
	invitation_created: m.audit_action_invitation_created,
	invitation_revoked: m.audit_action_invitation_revoked,
	invitation_accepted: m.audit_action_invitation_accepted,
	invitation_refused: m.audit_action_invitation_refused,
	user_disabled: m.audit_action_user_disabled,
	user_enabled: m.audit_action_user_enabled,
	admin_granted: m.audit_action_admin_granted,
	admin_revoked: m.audit_action_admin_revoked,
	data_key_created: m.audit_action_data_key_created,
	recovery_kit_created: m.audit_action_recovery_kit_created,
	recovery_kit_confirmed: m.audit_action_recovery_kit_confirmed,
	data_key_recovered: m.audit_action_data_key_recovered,
	key_file_rotated: m.audit_action_key_file_rotated,
	data_key_replaced: m.audit_action_data_key_replaced,
	data_key_rotated: m.audit_action_data_key_rotated,
	item_disposed: m.audit_action_item_disposed,
	item_disposal_undone: m.audit_action_item_disposal_undone,
	sensitive_rate_limited: m.audit_action_sensitive_rate_limited,
	data_exported: m.audit_action_data_exported,
	data_imported: m.audit_action_data_imported,
	import_uploaded: m.audit_action_import_uploaded,
	import_undone: m.audit_action_import_undone,
	trash_emptied: m.audit_action_trash_emptied
};

export function actionLabel(action: string): string {
	return Object.hasOwn(LABELS, action) ? LABELS[action]() : m.audit_action_other({ action });
}

/** The actions with a name, for the test. */
export const LABELLED_ACTIONS: readonly string[] = Object.keys(LABELS);
