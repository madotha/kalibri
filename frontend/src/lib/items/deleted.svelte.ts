/**
 * The item just moved to the trash from its page: the list says so and offers "Rückgängig". Memory only; it is gone
 * once the list has shown it.
 */
export const lastDeleted = $state<{ id: string | null }>({ id: null });
