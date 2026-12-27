// Draws the app icons (PNG) from the drawing in ../concept/design, so they can be made again at any time:
// ./dev npm run icons. The output goes to static/ and is committed; nothing is loaded at build time. Ported from Gefuel.
//
//   icon-192.png, icon-512.png     the tile with its rounded corners, purpose "any"
//   icon-maskable-192/512.png      a full square; the mark inside the safe zone (a circle of 40 % of the width),
//                                  so any mask fits
//   apple-touch-icon.png (180)     a full square without transparency (iOS rounds it itself and fills gaps with black)
// The favicon, static/favicon.svg, is the drawing itself.
import { Resvg } from '@resvg/resvg-js';
import { readFileSync, writeFileSync } from 'node:fs';

const drawing = readFileSync(
	new URL('../../concept/design/logo-kalibri-icon.svg', import.meta.url),
	'utf8'
);
const out = new URL('../static/', import.meta.url);

const TILE = /<rect [^>]*\/>/;
const tile = drawing.match(TILE)?.[0];
const colour = tile?.match(/fill="(#[0-9a-f]{6})"/i)?.[1];
if (!colour) throw new Error('the drawing has no coloured tile');
/** The hummingbird without its tile (the drawing is 64 x 64 units). */
const mark = drawing
	.slice(drawing.indexOf('>') + 1, drawing.lastIndexOf('</svg>'))
	.replace(TILE, '');

// The mark's extent in units (8..58 wide, 9..56 high): its centre, and how far its corners are from it.
const CENTRE = [33, 32.5];
const HALF_DIAGONAL = Math.hypot(25, 23.5);

/** A full square in the tile's colour with the mark at `scale` px per unit, centred. */
function square(size, scale) {
	const x = size / 2 - CENTRE[0] * scale;
	const y = size / 2 - CENTRE[1] * scale;
	return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 ${size} ${size}"><rect width="${size}" height="${size}" fill="${colour}"/><g transform="translate(${x} ${y}) scale(${scale})">${mark}</g></svg>`;
}

const png = (svg, size) =>
	new Resvg(svg, { fitTo: { mode: 'width', value: size } }).render().asPng();

const files = {};
for (const size of [192, 512]) {
	files[`icon-${size}.png`] = png(drawing, size);
	files[`icon-maskable-${size}.png`] = png(square(size, (0.4 * size) / HALF_DIAGONAL), size);
}
files['apple-touch-icon.png'] = png(square(180, 180 / 64), 180);

for (const [name, content] of Object.entries(files)) {
	writeFileSync(new URL(name, out), content);
	console.log(`wrote static/${name}`);
}
