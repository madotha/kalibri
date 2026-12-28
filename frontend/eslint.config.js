import js from '@eslint/js';
import svelte from 'eslint-plugin-svelte';
import globals from 'globals';
import ts from 'typescript-eslint';

export default ts.config(
	{
		ignores: [
			'build/',
			'test-results/',
			'.svelte-kit/',
			'src/lib/paraglide/',
			'node_modules/',
			// Generated from backend/openapi.json by ./dev openapi
			'src/lib/api/schema.d.ts'
		]
	},
	js.configs.recommended,
	...ts.configs.recommended,
	...svelte.configs.recommended,
	{
		languageOptions: { globals: { ...globals.browser, ...globals.node } }
	},
	{
		files: ['**/*.svelte', '**/*.svelte.ts'],
		languageOptions: { parserOptions: { parser: ts.parser } }
	},
	{
		// Money and counts are whole numbers: no floating point in the calculations (the server's side of this rule is
		// scripts/float-check.sh). No comment can switch a rule off here.
		files: ['src/lib/calc/**/*.ts'],
		ignores: ['**/*.test.ts'],
		linterOptions: { noInlineConfig: true },
		rules: {
			'no-restricted-syntax': [
				'error',
				...[
					['Literal[raw=/^[0-9_]*[.]|^[0-9_]+[eE]-/]', 'a number with decimals'],
					[
						"BinaryExpression[operator='/']:not(FunctionDeclaration[id.name='quotient'] BinaryExpression)",
						'a division outside quotient()'
					],
					["AssignmentExpression[operator='/=']", 'a division outside quotient()'],
					["AssignmentExpression[operator='**='], BinaryExpression[operator='**']", 'a power'],
					["UnaryExpression[operator='+']", 'a conversion to number'],
					[
						"CallExpression[callee.name='Number']:not(FunctionDeclaration[id.name='result'] CallExpression)",
						'a conversion to number outside result()'
					],
					['Identifier[name=/^(Math|parseFloat|parseInt|valueAsNumber)$/]', 'floating point'],
					['MemberExpression[property.name=/^(toFixed|toPrecision|EPSILON)$/]', 'floating point']
				].map(([selector, what]) => ({
					selector,
					message: `No floating point in the calculations: ${what}.`
				}))
			]
		}
	}
);
