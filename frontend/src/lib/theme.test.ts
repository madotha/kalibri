import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

/** The design tokens in app.css, light and dark: contrast of the pairs that are used, and the colours of the logo. */
const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8');
const css = read('../app.css').replace(/\/\*[\s\S]*?\*\//g, '');

const colours = (block: string): Record<string, string> =>
	Object.fromEntries(
		[...block.matchAll(/--([\w-]+):\s*(#[0-9a-f]{6});/g)].map((m) => [m[1], m[2]])
	);
const dark = css.indexOf('@media (prefers-color-scheme: dark)');
const themes = {
	light: colours(css.slice(0, dark)),
	dark: colours(css.slice(dark, css.indexOf('*::before')))
};

function luminance(hex: string): number {
	const [r, g, b] = [1, 3, 5].map((at) => {
		const c = parseInt(hex.slice(at, at + 2), 16) / 255;
		return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
	});
	return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(x: string, y: string): number {
	const [low, high] = [luminance(x), luminance(y)].sort((a, b) => a - b);
	return (high + 0.05) / (low + 0.05);
}

const text = ['text', 'muted', 'primary', 'danger'].flatMap((top) =>
	['bg', 'surface'].map((below) => [top, below])
);
const pairs: [string, string, number][] = [
	...text.map(([top, below]): [string, string, number] => [top, below, 4.5]),
	['on-primary', 'primary', 4.5],
	['primary', 'tint', 4.5],
	['warn', 'warn-bg', 4.5],
	['ok', 'ok-bg', 4.5],
	['ok', 'bg', 4.5],
	['text', 'surface2', 4.5],
	['danger', 'danger-bg', 4.5],
	['field-border', 'bg', 3],
	['field-border', 'surface', 3],
	['qr-dark', 'qr-light', 7]
];

describe.each(Object.entries(themes))('%s theme', (_, tokens) => {
	it.each(pairs)('%s on %s has a contrast of at least %s', (top, below, least) => {
		expect(contrast(tokens[top], tokens[below])).toBeGreaterThanOrEqual(least);
	});
});

it('dark has a value for every colour of light', () => {
	expect(Object.keys(themes.dark).sort()).toEqual(Object.keys(themes.light).sort());
});

describe.each(Object.entries(themes))('logo, %s', (theme, tokens) => {
	const file = read(`../../../docs/logo-${theme}.svg`);
	const component = read('./ui/Logo.svelte');

	it('is drawn in the app as in docs/', () => {
		const shapes = (svg: string) => [...svg.matchAll(/\sd="([^"]+)"/g)].map((m) => m[1]);
		expect(shapes(component)).toEqual(shapes(file));
		expect([...file.matchAll(/fill="(#[0-9a-f]{6})"/g)].map((m) => m[1])).toEqual(
			['wing', 'primary', 'brass', 'eye'].map((token) => tokens[token])
		);
	});
});
