import { m } from '#lib/paraglide/messages.js';
import type { Failure } from './client.ts';

/** The sentence for a failed call; the server sends codes only. */
export function failureMessage(failure: Failure): string {
	switch (failure.kind) {
		case 'network':
			return m.error_network();
		case 'retry':
			return failure.status === 429 && failure.seconds !== null
				? m.error_retry({ seconds: failure.seconds })
				: m.error_retry_later();
		case 'problem':
			return failure.code === 'invalid_credentials' ? m.login_failed() : m.error_unknown();
		default:
			return m.error_unknown();
	}
}
