// The licence check for npm packages, the counterpart of cargo-deny's [licenses] in
// backend/deny.toml (concept/repo-and-process.md 8). Run by `./dev audit` in the Node.js
// container: node ../scripts/npm-licences.mjs [package-lock.json]
//
// It reads the licence npm records for every package in the lock file (lockfileVersion 3), so it
// needs no network and no extra package. Every package counts, devDependencies too: the app ships
// as a static build, so what reaches the browser is listed there (as for `npm audit`). A package
// passes when its SPDX expression can be satisfied with licences of the list below: for `OR` one
// side is enough, for `AND` both are needed. A package without a licence fails.
import { readFileSync } from 'node:fs';

// Usable in a program distributed under AGPL-3.0-or-later. Keep in step with backend/deny.toml;
// the entries after the blank line are used by npm packages only.
const ALLOWED = new Set([
	'MIT',
	'Apache-2.0',
	'Apache-2.0 WITH LLVM-exception',
	'BSD-2-Clause',
	'BSD-3-Clause',
	'ISC',
	'Unicode-3.0',
	'Zlib',
	'CC0-1.0',
	'MPL-2.0',
	'CDLA-Permissive-2.0',

	// Permissive (zero-clause BSD, Blue Oak Model License), and the Python Software Foundation
	// licence of `argparse` (a port of Python's module), which is compatible with the GPL.
	'0BSD',
	'BlueOak-1.0.0',
	'Python-2.0'
]);

// Tokens of an SPDX expression: parentheses, AND, OR, and licence ids (with WITH <exception>).
function tokens(expression) {
	return expression
		.replace(/\(/g, ' ( ')
		.replace(/\)/g, ' ) ')
		.trim()
		.split(/\s+/)
		.reduce((out, word) => {
			// "A WITH B" is one licence.
			if (out.length >= 2 && out[out.length - 1] === 'WITH') {
				out.pop();
				out[out.length - 1] = `${out[out.length - 1]} WITH ${word}`;
			} else {
				out.push(word);
			}
			return out;
		}, []);
}

// Is the expression satisfied by allowed licences? OR binds weaker than AND.
export function allowed(expression) {
	const list = tokens(expression);
	let at = 0;
	const primary = () => {
		const token = list[at++];
		if (token === '(') {
			const value = or();
			if (list[at++] !== ')') throw new Error(`unbalanced parentheses in "${expression}"`);
			return value;
		}
		if (token === undefined || token === ')' || token === 'AND' || token === 'OR') {
			throw new Error(`cannot read "${expression}"`);
		}
		return ALLOWED.has(token);
	};
	const and = () => {
		let value = primary();
		while (list[at] === 'AND') {
			at++;
			value = primary() && value;
		}
		return value;
	};
	const or = () => {
		let value = and();
		while (list[at] === 'OR') {
			at++;
			value = and() || value;
		}
		return value;
	};
	const value = or();
	if (at !== list.length) throw new Error(`cannot read "${expression}"`);
	return value;
}

function main() {
	const file = process.argv[2] ?? 'package-lock.json';
	const lock = JSON.parse(readFileSync(file, 'utf8'));
	if (lock.lockfileVersion !== 3) {
		console.error(`npm-licences: ${file} is not lockfileVersion 3`);
		process.exit(1);
	}
	const refused = [];
	let checked = 0;
	for (const [path, pkg] of Object.entries(lock.packages ?? {})) {
		// The root is this project; a link points to a folder of it.
		if (path === '' || pkg.link) continue;
		checked++;
		const name = path.replace(/^.*node_modules\//, '');
		const licence = typeof pkg.license === 'string' ? pkg.license.trim() : '';
		let ok = false;
		try {
			ok = licence !== '' && allowed(licence);
		} catch {
			ok = false;
		}
		if (!ok) refused.push(`${name}@${pkg.version}: ${licence || 'no licence given'}`);
	}
	if (refused.length > 0) {
		console.error('npm-licences: not on the list of allowed licences (scripts/npm-licences.mjs):');
		for (const line of refused) console.error(`    ${line}`);
		process.exit(1);
	}
	console.log(`npm-licences: ok (${checked} packages)`);
}

if (import.meta.url === `file://${process.argv[1]}`) main();
