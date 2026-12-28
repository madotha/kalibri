import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { nameKey } from './name-key.ts';

const vectors = JSON.parse(
	readFileSync(new URL('../../../../testdata/name-keys.json', import.meta.url), 'utf8')
) as [string, string][];

it.each(vectors)('the key of %j is %j, as on the server', (name, key) => {
	expect(nameKey(name)).toBe(key);
});
