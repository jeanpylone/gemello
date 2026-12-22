import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

export default defineConfig({
	plugins: [
		sveltekit({
			compilerOptions: {
				// Force runes mode for the project, except for libraries. Can be removed in svelte 6.
				runes: ({ filename }) =>
					filename.split(/[/\\]/).includes('node_modules') ? undefined : true
			},
			// Single-page app embedded in the gemello binary (see crates/gemello-hub).
			adapter: adapter({ fallback: 'index.html' })
		})
	],
	server: {
		// `npm run dev` talks to a hub started with `gemello serve`.
		proxy: { '/api': 'http://127.0.0.1:7460' }
	}
});
