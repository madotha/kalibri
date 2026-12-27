/** Whether the page runs as the installed app, without the browser's bars. Ported from Gefuel. */
export function isStandalone(): boolean {
	if (typeof navigator === 'undefined') return false;
	return (
		(navigator as Navigator & { standalone?: boolean }).standalone === true ||
		(typeof matchMedia === 'function' && matchMedia('(display-mode: standalone)').matches)
	);
}
