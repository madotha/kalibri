import { MediaQuery } from 'svelte/reactivity';

/**
 * Whether the window is wide enough for the session's table (concept/flows.md 3.2); else the lines are cards (3.1).
 * The width decides, not the kind of device: the table needs the room, and every button keeps its touch size.
 */
export const desk = new MediaQuery('min-width: 64rem');
