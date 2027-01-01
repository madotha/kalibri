import { describe, expect, it } from 'vitest';
import { safeUrl } from './links.ts';

describe('safeUrl', () => {
	it('keeps http and https links', () => {
		expect(safeUrl('https://shop.example.org/a?b=1')).toBe('https://shop.example.org/a?b=1');
		expect(safeUrl('HTTP://shop.example.org')).toBe('HTTP://shop.example.org');
	});

	it('makes text of every other scheme, a relative path and nothing', () => {
		for (const url of [
			'javascript:alert(1)',
			' javascript:alert(1)',
			'JaVaScRiPt:alert(1)',
			'data:text/html,<script>alert(1)</script>',
			'vbscript:x',
			'//shop.example.org',
			'/items',
			'https:///path',
			' https://shop.example.org',
			'',
			null,
			undefined
		]) {
			expect(safeUrl(url), String(url)).toBeNull();
		}
	});
});
