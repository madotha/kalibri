/**
 * T9 (concept/security-and-privacy.md 2 and 7): a stored link is a link only when it is `http(s)`; anything else
 * (`javascript:`, `data:`, a relative path) stays text. Links open with `rel="noopener noreferrer"` (the shop does
 * not learn where the click came from); the pages set that next to each use.
 */
export function safeUrl(url: string | null | undefined): string | null {
	return url && /^https?:\/\/[^\s/]/i.test(url.trim()) && url.trim() === url ? url : null;
}
