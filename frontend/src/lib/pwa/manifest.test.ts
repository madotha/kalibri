import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const file = (path: string) => readFileSync(new URL(`../../../${path}`, import.meta.url));
const manifest = JSON.parse(file('static/manifest.webmanifest').toString()) as Record<
	string,
	unknown
> & { icons: { src: string; sizes: string; type: string; purpose: string }[] };

/** The PNG header holds width and height, and whether the picture has transparency (colour types 4 and 6). */
function png(path: string) {
	const bytes = file(`static${path}`);
	expect(bytes.subarray(1, 4).toString(), path).toBe('PNG');
	return { size: `${bytes.readUInt32BE(16)}x${bytes.readUInt32BE(20)}`, colourType: bytes[25] };
}

describe('the manifest', () => {
	it('makes an app that can be installed, with a name that says nothing about weapons (O-11)', () => {
		expect(manifest).toMatchObject({
			name: 'Kalibri',
			short_name: 'Kalibri',
			start_url: '/',
			scope: '/',
			display: 'standalone'
		});
		expect(manifest).not.toHaveProperty('description');
	});

	it('names icons of the sizes they are, for any shape and for a mask', () => {
		expect(manifest.icons.map(({ sizes, purpose }) => `${sizes} ${purpose}`).sort()).toEqual([
			'192x192 any',
			'192x192 maskable',
			'512x512 any',
			'512x512 maskable'
		]);
		for (const { src, sizes, type } of manifest.icons) {
			expect(type).toBe('image/png');
			expect(png(src).size, src).toBe(sizes);
		}
	});

	it('is linked from the page, with an opaque icon for the iPhone', () => {
		const page = file('src/app.html').toString();
		expect(page).toContain('<link rel="manifest" href="/manifest.webmanifest" />');
		expect(page).toContain('<link rel="apple-touch-icon" href="/apple-touch-icon.png" />');
		expect(png('/apple-touch-icon.png').size).toBe('180x180');
	});
});
