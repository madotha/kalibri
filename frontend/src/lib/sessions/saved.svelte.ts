/**
 * What the last save or delete did, for the page that follows: it says so once. Memory only.
 */
export const lastSaved = $state<{ text: string | null }>({ text: null });
export const lastDeletedSession = $state<{ id: string | null }>({ id: null });
