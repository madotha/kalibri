import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { LABELLED_ACTIONS, actionLabel } from './audit.ts';

// The action strings of the server, from the list of actions in its audit module.
const source = readFileSync(
	new URL('../../../../backend/crates/kalibri/src/db/audit.rs', import.meta.url),
	'utf8'
);
const serverActions = [...source.matchAll(/^\s+\w+ => "([a-z_]+)", (?:Account|Inventory);$/gm)].map(
	(found) => found[1]
);

describe('audit actions', () => {
	it('names exactly the actions of the server', () => {
		expect(serverActions.length).toBeGreaterThan(40);
		expect([...LABELLED_ACTIONS].sort()).toEqual([...serverActions].sort());
	});

	it('shows an unknown action by its string', () => {
		expect(actionLabel('login_succeeded')).not.toContain('login_succeeded');
		expect(actionLabel('made_up_action')).toContain('made_up_action');
	});
});
