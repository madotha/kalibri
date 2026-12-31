import { m } from '#lib/paraglide/messages.js';
import type { Failure } from './client.ts';

/** The sentence for a failed call; the server sends codes only. */
export function failureMessage(failure: Failure): string {
	switch (failure.kind) {
		case 'network':
			return m.error_network();
		case 'retry':
			if (failure.code === 'oidc_unavailable') return m.error_oidc_unavailable();
			return failure.status === 429 && failure.seconds !== null
				? m.error_retry({ seconds: failure.seconds })
				: m.error_retry_later();
		case 'password_change_required':
			return m.error_password_change_required();
		case 'second_factor_required':
			return m.error_second_factor_required();
		case 'step_up_required':
			return m.error_step_up_required();
		case 'unauthorized':
			switch (failure.code) {
				case 'totp_attempts_used_up':
					return m.error_totp_attempts_used_up();
				case 'totp_reset':
					return m.error_totp_reset();
				default:
					return m.error_signed_out();
			}
		case 'validation':
			// The fields say what is wrong.
			return '';
		case 'problem':
			switch (failure.code) {
				case 'invalid_credentials':
					return m.login_failed();
				case 'cross_site':
					return m.error_cross_site();
				case 'totp_already_enabled':
					return m.error_totp_already_enabled();
				case 'totp_not_enabled':
					return m.error_totp_not_enabled();
				case 'totp_not_started':
					return m.error_totp_not_started();
				case 'password_login_disabled':
					return m.error_password_login_disabled();
				case 'oidc_unavailable':
					return m.error_oidc_unavailable();
				case 'oidc_not_configured':
					return m.error_oidc_not_configured();
				case 'no_linked_identity':
					return m.error_no_linked_identity();
				case 'last_sign_in_method':
					return m.error_last_sign_in_method();
				case 'no_break_glass_admin':
					return m.error_no_break_glass_admin();
				case 'invitation_invalid':
					return m.error_invitation_invalid();
				case 'too_many_open_invitations':
					return m.error_too_many_open_invitations();
				case 'own_account':
					return m.error_own_account();
				case 'last_admin':
					return m.error_last_admin();
				case 'user_disabled':
					return m.error_user_disabled();
				case 'target_is_admin':
					return m.error_target_is_admin();
				case 'single_sign_on_only':
					return m.error_single_sign_on_only();
				case 'box_number_taken':
					return m.error_box_number_taken({
						numbers: (failure.taken ?? []).map((t) => `#${t.box_no}`).join(', ')
					});
				case 'event_final':
					return m.error_event_final();
				case 'has_sessions':
					return m.error_has_sessions();
				case 'participant_in_use':
					return m.error_participant_in_use();
				case 'settlement_incomplete':
					return m.error_settlement_incomplete();
				case 'event_in_trash':
					return m.error_event_in_trash();
				case 'stock_changed':
					return m.error_stock_changed();
				case 'mount_changed':
					return m.error_mount_changed();
				case 'in_use':
					return m.error_in_use();
				case 'used_in_sessions':
					return m.error_used_in_sessions();
				case 'merge_mismatch':
					return m.error_merge_mismatch();
				case 'version_conflict':
					return m.error_version_conflict();
				case 'not_found':
					return m.error_not_found();
				case 'data_key_unavailable':
					return m.error_data_key_unavailable();
				case 'recovery_kit_missing':
					return m.error_recovery_kit_missing();
				case 'recovery_kit_unconfirmed':
					return m.error_recovery_kit_unconfirmed();
				default:
					return m.error_unknown();
			}
		default:
			return m.error_unknown();
	}
}

/**
 * The sentence for `?oidc_error=<code>`, which the server adds when it sends the browser back from the identity
 * provider without a sign-in, a link or a step-up.
 */
export function oidcErrorMessage(code: string): string {
	switch (code) {
		case 'denied':
			return m.oidc_error_denied();
		case 'not_linked':
			return m.oidc_error_not_linked();
		case 'already_linked':
			return m.oidc_error_already_linked();
		case 'unavailable':
			return m.error_oidc_unavailable();
		case 'signed_out':
			return m.oidc_error_signed_out();
		case 'invalid_state':
			return m.oidc_error_invalid_state();
		case 'other_identity':
			return m.oidc_error_other_identity();
		case 'invitation_invalid':
			return m.error_invitation_invalid();
		case 'username_taken':
			return m.oidc_error_username_taken();
		default:
			return m.oidc_error_failed();
	}
}

/** The longest text of the item fields (concept/data-model.md 3), for "too long". */
const ITEM_TEXT_MAX: Record<string, number> = {
	model: 100,
	description: 2000,
	label: 30,
	article_no: 100,
	purchase_url: 500,
	serial_number: 100,
	notes: 2000,
	lender: 100,
	buyer: 100,
	remark: 1000
};

/** The sentence for a rejected field (`field`, `code` as the server sends them). */
export function fieldMessage(field: string, code: string): string {
	if (code === 'too_long' && field in ITEM_TEXT_MAX) {
		return m.field_text_too_long_max({ max: ITEM_TEXT_MAX[field] });
	}
	switch (`${field}:${code}`) {
		case 'label:taken':
			return m.field_label_taken();
		case 'category_id:mounted':
			return m.field_category_mounted();
		case 'category_id:in_sessions':
			return m.field_category_in_sessions();
		case 'host_id:invalid':
		case 'mount:invalid':
			return m.field_host_invalid();
		case 'on:invalid':
			return m.field_mount_date_invalid();
		case 'accessory_ids:invalid':
			return m.field_accessories_returned();
		case 'quantity:invalid':
			return m.field_quantity_invalid();
		case 'round_count_start:invalid':
			return m.field_whole_invalid();
		case 'list_price_rappen:invalid':
		case 'paid_price_rappen:invalid':
		case 'prep_rate_rappen:invalid':
		case 'unit_price_rappen:invalid':
		case 'foreign_price_rappen:invalid':
		case 'price_rappen:invalid':
			return m.field_money_invalid();
		case 'calibre_ids:invalid':
			return m.field_calibres_invalid();
		case 'price:invalid':
		case 'shipping_rappen:invalid':
		case 'default_price_rappen:invalid':
			return m.field_money_invalid();
		case 'counted:out_of_box':
		case 'rounds:out_of_box':
		case 'used:out_of_box':
			return m.field_out_of_box();
		case 'rounds:invalid':
		case 'boxes:invalid':
		case 'counted:invalid':
		case 'used:invalid':
		case 'rounds_per_box:invalid':
		case 'default_rounds:invalid':
			return m.field_count_invalid();
		case 'rounds_initial:invalid':
			return m.field_box_size_invalid();
		case 'box_no:invalid':
			return m.field_box_no_invalid();
		case 'lines:too_many_boxes':
			return m.field_too_many_boxes();
		case 'lines:too_long':
			return m.field_too_many_lines();
		case 'bullet_weight_tenths_gr:invalid':
			return m.field_bullet_weight_invalid();
		case 'lender:invalid':
			return m.field_lender_invalid();
		case 'ownership:invalid':
			return m.field_ownership_returned();
		case 'disposal_kind:invalid':
			return m.field_disposal_returned();
		case 'purchase_url:invalid':
			return m.field_url_invalid();
		case 'current_password:incorrect':
			return m.field_current_password_incorrect();
		case 'password:incorrect':
			return m.field_password_incorrect();
		case 'code:incorrect':
			return m.field_code_incorrect();
		case 'code:locked':
			return m.field_code_locked();
		case 'new_password:unchanged':
			return m.field_new_password_unchanged();
		case 'new_username:invalid':
			return m.field_username_invalid();
		case 'new_username:taken':
			return m.field_username_taken();
		case 'new_username:not_allowed':
			return m.field_username_not_allowed();
		case 'username:invalid':
			return m.field_username_invalid();
		case 'username:taken':
			return m.field_username_taken();
		case 'username:reserved':
			return m.field_username_reserved();
		case 'repeat:mismatch':
			return m.field_password_mismatch();
		case 'instance_name:invalid':
		case 'display_name:invalid':
		case 'note:invalid':
			return m.field_text_invalid();
		case 'default_language:unsupported':
			return m.field_language_unsupported();
		case 'boxes:sum':
			return m.field_boxes_sum();
		case 'shots:invalid':
		case 'consumed:invalid':
		case 'defective:invalid':
			return m.field_count_invalid();
		case 'defective:too_large':
			return m.field_defective_too_large();
		case 'defective:required':
			return m.field_defective_required();
		case 'defect_cause:invalid':
			return m.field_text_invalid();
		case 'name:taken':
			return m.field_list_name_taken();
		case 'aliases:taken':
			return m.field_alias_taken();
		case 'url:invalid':
			return m.field_url_invalid();
		case 'name:invalid':
		case 'aliases:invalid':
			return m.field_list_name_invalid();
		case 'rate_rappen:invalid':
			return m.field_money_invalid();
		case 'url:too_long':
			return m.field_text_too_long();
		case 'aliases:too_long':
			return m.field_aliases_too_many();
		case 'low_stock_rounds:invalid':
			return m.field_rounds_invalid();
	}
	switch (code) {
		case 'required':
			return m.field_required();
		case 'too_short':
			return m.field_password_too_short();
		case 'too_long':
			return field.endsWith('password') ? m.field_password_too_long() : m.field_name_too_long();
		case 'too_common':
			return m.field_password_too_common();
		case 'same_as_username':
			return m.field_password_same_as_username();
		default:
			return m.field_invalid();
	}
}
