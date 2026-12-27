import { render } from 'svelte/server';
import { describe, expect, it } from 'vitest';
import { ChoiceGroup, NumberInput, TextField } from './index.ts';

// The fields are on no page yet: this keeps their markup honest until the browser tests of those steps cover them.
describe('fields', () => {
	it('a number field ties label, hint and error to a text input with a keypad', () => {
		const { body } = render(NumberInput, {
			props: { label: 'L', unit: 'CHF', hint: 'H', error: 'E', mode: 'numeric' }
		});
		const id = /<label for="([^"]+)"/.exec(body)?.[1];
		expect(body).toContain(`id="${id}"`);
		expect(body).toContain(`aria-describedby="${id}-error ${id}-hint"`);
		expect(body).toContain('inputmode="numeric"');
		expect(body).toContain('aria-invalid="true"');
		expect(body).not.toContain('type="number"');
	});

	it('a text field has a label and is valid without an error', () => {
		const { body } = render(TextField, { props: { label: 'L' } });
		const id = /<label for="([^"]+)"/.exec(body)?.[1];
		expect(body).toContain(`id="${id}"`);
		expect(body).not.toContain('aria-invalid');
		expect(body).not.toContain('aria-describedby');
	});
});

describe('choice group', () => {
	it('is a group of native radio buttons with a legend, a hint and an error', () => {
		const { body } = render(ChoiceGroup, {
			props: {
				label: 'Sprache',
				options: [
					{ value: 'de', label: 'Deutsch', lang: 'de' },
					{ value: 'en', label: 'English', lang: 'en' }
				],
				value: 'en',
				hint: 'H',
				error: 'E'
			}
		});
		expect(body).toMatch(/<legend[^>]*>Sprache<\/legend>/);
		expect(body.match(/type="radio"/g)).toHaveLength(2);
		expect(body).toMatch(/value="en"[^>]*checked/);
		const id = /id="([^"]+)-error"/.exec(body)?.[1];
		expect(body).toContain(`aria-describedby="${id}-error ${id}-hint"`);
	});
});
