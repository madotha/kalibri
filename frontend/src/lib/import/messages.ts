/** The sentences for the codes of the import (backend/crates/kalibri/src/api/import.rs). */
import type { Failure, ImportField, ImportList, ImportProblem, SheetKind } from '../api/client.ts';
import { failureMessage } from '../api/messages.ts';
import { formatDate, formatNumber } from '../number.ts';
import { m } from '../paraglide/messages.js';

export function fieldLabel(field: ImportField, kind: SheetKind): string {
	const ammo = kind === 'ammo';
	const usage = kind === 'sessions';
	switch (field) {
		case 'category':
			return m.items_f_category();
		case 'subcategory':
			return m.items_f_subcategory();
		case 'manufacturer':
			return ammo ? m.ammo_f_brand() : m.items_f_manufacturer();
		case 'model':
			return m.items_f_model();
		case 'calibre':
			return usage ? m.lists_calibres() : m.items_f_calibres();
		case 'serial_number':
			return m.items_f_serial();
		case 'description':
			return usage ? m.imp_f_ammo_description() : m.items_f_description();
		case 'remark':
			if (usage) return m.ses_line_note();
			return ammo ? m.imp_f_remark_box() : m.imp_f_remark();
		case 'label':
			return m.items_f_label();
		case 'quantity':
			return m.items_f_quantity();
		case 'list_price':
			return m.items_f_list_price();
		case 'paid_price':
			return ammo ? m.imp_f_price_total() : m.items_f_paid_price();
		case 'purchase_date':
			return m.items_f_purchase_date();
		case 'vendor':
			return m.items_f_vendor();
		case 'url':
			return m.items_f_url();
		case 'article_no':
			return m.items_f_article_no();
		case 'box_no':
			return m.ammo_f_box_no();
		case 'rounds':
			return m.imp_f_rounds();
		case 'rounds_used':
			return m.ammo_f_used();
		case 'rounds_remaining':
			return m.ammo_f_remaining();
		case 'price_per_round':
			return m.imp_f_price_per_round();
		case 'lot_no':
			return m.ammo_f_lot();
		case 'date':
			return m.ses_date();
		case 'ammo_brand':
			return m.imp_f_ammo_brand();
		case 'shots':
			return m.ses_shots();
		case 'defective':
			return m.ses_defective();
		case 'defect_cause':
			return m.ses_defect_cause();
		case 'approximate':
			return m.imp_f_approximate();
		case 'place':
			return m.imp_f_place();
		case 'facility':
			return m.imp_f_facility();
		case 'session_note':
			return m.imp_f_session_note();
	}
}

/**
 * A value of the preview as the app writes dates and amounts, where the file's text is unambiguous (a workbook's
 * dates and numbers arrive as `2019-04-12` and `89.9`); anything else stays as written.
 */
export function shownValue(field: ImportField, value: string): string {
	if ((field === 'purchase_date' || field === 'date') && /^\d{4}-\d{2}-\d{2}$/.test(value)) {
		return formatDate(value);
	}
	if ((field === 'list_price' || field === 'paid_price') && /^\d+(\.\d{1,2})?$/.test(value)) {
		return formatNumber(value, 2);
	}
	return value;
}

export const kindLabel = (kind: SheetKind | 'skip'): string =>
	({
		items: m.imp_kind_items,
		ammo: m.imp_kind_ammo,
		sessions: m.imp_kind_sessions,
		skip: m.imp_kind_skip
	})[kind]();

export function importListLabel(list: ImportList): string {
	switch (list) {
		case 'category':
			return m.lists_item_categories();
		case 'subcategory':
			return m.imp_list_subcategories();
		case 'manufacturer':
			return m.lists_manufacturers();
		case 'vendor':
			return m.lists_vendors();
		case 'calibre':
			return m.lists_calibres();
		case 'ammo_category':
			return m.lists_ammo_categories();
		case 'place':
			return m.lists_places();
		case 'facility':
			return m.imp_list_facilities();
	}
}

/** A problem of a row; never with the value. */
export function problemMessage(problem: ImportProblem, kind: SheetKind): string {
	const field = problem.field ? fieldLabel(problem.field, kind) : '';
	const said = () => {
		switch (problem.code) {
			case 'required':
				return m.imp_p_required();
			case 'too_long':
				return m.imp_p_too_long();
			case 'taken':
				return m.imp_p_taken();
			case 'twice_in_file':
				return m.imp_p_twice_in_file();
			case 'not_for_kind':
				return m.imp_p_not_for_kind();
			case 'duplicate_number':
				return m.imp_p_duplicate_number();
			case 'number_given':
				return m.imp_p_number_given();
			case 'more_than_box':
				return m.imp_p_more_than_box();
			case 'mismatch':
				return m.imp_p_mismatch();
			case 'future_date':
				return m.imp_p_future_date();
			case 'serial_twice':
				return m.imp_p_serial_twice();
			case 'serial_exists':
				return m.imp_p_serial_exists();
			case 'weapon_ambiguous':
				return m.imp_p_weapon_ambiguous();
			default:
				return m.imp_p_invalid();
		}
	};
	return field ? `${field}: ${said()}` : said();
}

/** A rejected member of the plan (`422`), as one sentence each. */
export function planMessage(field: string, code: string): string {
	if (field === 'file') {
		switch (code) {
			case 'empty':
				return m.imp_file_empty();
			case 'too_large':
				return m.imp_file_too_large();
			case 'unsupported_type':
				return m.imp_file_unsupported();
			case 'unpacked_too_large':
				return m.imp_file_unpacked();
			case 'too_many_sheets':
				return m.imp_file_sheets();
			case 'too_many_rows':
				return m.imp_file_rows();
			case 'too_many_columns':
				return m.imp_file_columns();
			case 'too_many_cells':
				return m.imp_file_cells();
			case 'cell_too_long':
				return m.imp_file_cell();
			case 'too_much_text':
				return m.imp_file_text();
			default:
				return m.imp_file_unreadable();
		}
	}
	if (field === 'file_name') return m.imp_file_name();
	if (field === 'content') return m.imp_file_unreadable();
	if (field === 'products') return m.imp_e_duplicate_numbers();
	if (field === 'rows') {
		return code === 'nothing_to_import' ? m.imp_e_nothing() : m.imp_e_rows();
	}
	if (field === 'lists') return m.imp_e_lists();
	if (field === 'weapons') return m.imp_e_no_weapon_category();
	if (field === 'sheets') return m.imp_e_no_sheet();
	if (field.startsWith('boxes[')) {
		if (field.endsWith('.description')) return m.imp_e_description();
		return m.imp_e_boxes();
	}
	if (field.endsWith('.header_row')) return m.imp_e_header_row();
	if (field.endsWith('.columns')) {
		if (code === 'required') return m.imp_e_columns_required();
		return code === 'twice' ? m.imp_e_columns_twice() : m.imp_e_columns();
	}
	return m.imp_e_plan();
}

export const planMessages = (errors: { field: string; code: string }[]): string =>
	[...new Set(errors.map((e) => planMessage(e.field, e.code)))].join(' ');

export function importMessage(failure: Failure): string {
	if (failure.kind === 'validation') return planMessages(failure.errors);
	if (failure.kind === 'retry' && failure.code === 'busy') return m.imp_busy();
	if (failure.kind === 'problem') {
		switch (failure.code) {
			case 'payload_too_large':
				return m.imp_file_too_large();
			case 'data_key_unavailable':
				return m.imp_key_closed();
			case 'batch_changed':
				return m.imp_batch_changed();
			case 'already_undone':
				return m.imp_already_undone();
		}
	}
	return failureMessage(failure);
}
