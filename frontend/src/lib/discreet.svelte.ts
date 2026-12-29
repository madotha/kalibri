/**
 * Discreet mode (Diskretmodus, concept/security-and-privacy.md 6): hides counts, values and totals and shows an item by
 * its label or model only, against looks over the shoulder at the range. Remembered on this device until switched off;
 * it is a setting of the device, not of the account, so signing out leaves it as it is.
 */
const KEY = 'kalibri.discreet';

function stored(): boolean {
	try {
		return localStorage.getItem(KEY) === 'on';
	} catch {
		return false;
	}
}

export const discreet = $state({ on: stored() });

/** Switches it and remembers the choice (without storage it lasts as long as the page). */
export function setDiscreet(on: boolean): void {
	discreet.on = on;
	try {
		if (on) localStorage.setItem(KEY, 'on');
		else localStorage.removeItem(KEY);
	} catch {
		// Not remembered then.
	}
}

/** What stands in for a hidden value. */
export const HIDDEN = '•••';
