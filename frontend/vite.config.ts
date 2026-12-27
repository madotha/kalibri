import { paraglideVitePlugin } from '@inlang/paraglide-js';
import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vitest/config';

export default defineConfig({
	plugins: [
		paraglideVitePlugin({
			project: './project.inlang',
			outdir: './src/lib/paraglide',
			strategy: ['localStorage', 'preferredLanguage', 'baseLocale']
		}),
		// Single-page app: every route is answered by index.html (the backend serves it as fallback). `precompress`: the
		// backend sends the packed files to browsers that take them.
		sveltekit({
			adapter: adapter({
				pages: 'build',
				assets: 'build',
				fallback: 'index.html',
				strict: true,
				precompress: true
			}),
			// The app registers its worker itself, and only where the browser allows one (src/lib/pwa/update.svelte.ts).
			serviceWorker: { register: false }
		})
	],
	test: {
		include: ['src/**/*.test.ts']
	}
});
