import { fileURLToPath } from 'node:url';
import { tanstackRouter } from '@chord/com.npmjs.tanstack__router-plugin/vite';
import babel from '@rolldown/plugin-babel';
import tailwindcss from '@tailwindcss/vite';
import react, { reactCompilerPreset } from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

export default defineConfig({
	plugins: [
		react(),
		babel({ presets: [reactCompilerPreset()] }),
		tailwindcss(),
		tanstackRouter({
			routeTreeFileHeader: [
				'// @ts-nocheck',
				'// noinspection JSUnusedGlobalSymbols',
			],
			target: 'react',
		}),
	],

	build: {
		rollupOptions: {
			// The Hint Panel loads its own page, without Settings.
			input: {
				index: fileURLToPath(new URL('index.html', import.meta.url)),
				panel: fileURLToPath(new URL('panel.html', import.meta.url)),
			},
		},
	},

	// prevent vite from obscuring rust errors
	clearScreen: false,

	// tauri expects a fixed port, fail if that port is not available
	server: {
		port: 1420,
		strictPort: true,
		watch: {
			ignored: ['**/src-tauri/**'],
		},
	},
});
