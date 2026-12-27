import { describe, expect, it } from 'vitest';
import type { Me } from './api/client.ts';
import { pullsToRefresh, gate } from './gate.ts';

const me = (overrides: Partial<Me> = {}): Me => ({
	id: '0190f5d4-0000-7000-8000-000000000000',
	username: 'admin',
	display_name: 'Admin',
	is_admin: true,
	must_change_password: false,
	setup_pending: false,
	second_factor_enabled: false,
	second_factor_setup_required: false,
	language: null,
	color_mode: 'system',
	...overrides
});

describe('gate', () => {
	it('sends visitors without a session to the sign-in page', () => {
		const signedOut = { kind: 'unauthorized', code: 'unauthorized' } as const;
		expect(gate('/', null, signedOut)).toBe('/login');
		expect(gate('/setup', null, signedOut)).toBe('/login');
		expect(gate('/password', null, signedOut)).toBe('/login');
		expect(gate('/login', null, signedOut)).toBeNull();
	});

	it('keeps a session that must change its password on the password page', () => {
		const required = { kind: 'password_change_required' } as const;
		expect(gate('/', null, required)).toBe('/password');
		expect(gate('/setup', null, required)).toBe('/password');
		expect(gate('/login', null, required)).toBe('/password');
		expect(gate('/password', null, required)).toBeNull();
		// The same when the account says so (the answer to a sign-in).
		expect(gate('/', me({ must_change_password: true }), null)).toBe('/password');
		expect(gate('/password', me({ must_change_password: true }), null)).toBeNull();
	});

	it('leads an admin through the wizard until it is finished', () => {
		const pending = me({ setup_pending: true });
		expect(gate('/', pending, null)).toBe('/setup');
		expect(gate('/login', pending, null)).toBe('/setup');
		expect(gate('/password', pending, null)).toBe('/setup');
		expect(gate('/setup', pending, null)).toBeNull();
	});

	it('sends a finished account home from the first-run pages', () => {
		expect(gate('/', me(), null)).toBeNull();
		expect(gate('/login', me(), null)).toBe('/');
		expect(gate('/setup', me(), null)).toBe('/');
		expect(gate('/password', me({ is_admin: false }), null)).toBe('/');
	});

	it('keeps an account that must set up its second factor on that page', () => {
		const required = me({ is_admin: false, second_factor_setup_required: true });
		expect(gate('/', required, null)).toBe('/second-factor');
		expect(gate('/login', required, null)).toBe('/second-factor');
		expect(gate('/setup', required, null)).toBe('/second-factor');
		expect(gate('/second-factor', required, null)).toBeNull();
		expect(gate('/', null, { kind: 'second_factor_required' })).toBe('/second-factor');
		// A new password still comes first.
		expect(gate('/second-factor', me({ ...required, must_change_password: true }), null)).toBe(
			'/password'
		);
		// Once it is set up, the page is left.
		expect(gate('/second-factor', me({ is_admin: false, second_factor_enabled: true }), null)).toBe(
			'/'
		);
	});

	it('lets the wizard set up the second factor for an admin on the first run', () => {
		const first = me({ setup_pending: true, second_factor_setup_required: true });
		expect(gate('/', first, null)).toBe('/setup');
		expect(gate('/second-factor', first, null)).toBe('/setup');
		expect(gate('/setup', first, null)).toBeNull();
	});

	it('stays put when the server cannot be reached or answers with an error', () => {
		expect(gate('/', null, { kind: 'network' })).toBeNull();
		expect(gate('/login', null, { kind: 'network' })).toBeNull();
		const internal = { kind: 'problem', status: 500, code: 'internal', requestId: null } as const;
		expect(gate('/setup', null, internal)).toBeNull();
	});

	it('opens the invitation page without a session', () => {
		const signedOut = { kind: 'unauthorized', code: 'unauthorized' } as const;
		expect(gate('/invite', null, signedOut)).toBeNull();
		expect(gate('/invite', null, { kind: 'password_change_required' })).toBeNull();
		expect(gate('/invite', null, { kind: 'second_factor_required' })).toBeNull();
		expect(gate('/invite', me({ is_admin: false }), null)).toBeNull();
		// GET /me answers for a session that still has something to set up: it is not sent away either.
		expect(gate('/invite', me({ second_factor_setup_required: true }), null)).toBeNull();
		expect(gate('/invite', me({ must_change_password: true }), null)).toBeNull();
		expect(gate('/invite', me({ setup_pending: true }), null)).toBeNull();
		// Not a way around the sign-in for other pages.
		expect(gate('/invite/x', null, signedOut)).toBe('/login');
	});

	it('keeps the administration to admins', () => {
		expect(gate('/admin', me(), null)).toBeNull();
		expect(gate('/admin', me({ is_admin: false }), null)).toBe('/');
		expect(gate('/admin/users', me({ is_admin: false }), null)).toBe('/');
		expect(gate('/admin', null, { kind: 'unauthorized', code: 'unauthorized' })).toBe('/login');
	});
});

describe('pullsToRefresh', () => {
	it.each(['/', '/security', '/admin'])('pulls on %s', (path) => {
		expect(pullsToRefresh(path)).toBe(true);
	});
	it.each(['/login', '/password', '/setup', '/second-factor', '/invite'])(
		'does not on %s, a form',
		(path) => {
			expect(pullsToRefresh(path)).toBe(false);
		}
	);
});
