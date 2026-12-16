import type { StorybookConfig } from '@storybook/react-vite';

// Storybook builds with the app's own vite.config.ts: React Compiler, Tailwind and the router plugin.
const config: StorybookConfig = {
	framework: '@storybook/react-vite',
	stories: ['../stories/**/*.stories.tsx'],
	core: { disableTelemetry: true },
	// Prop tables need react-docgen-typescript, which does not run on TypeScript 7.
	typescript: { reactDocgen: false },
	viteFinal(viteConfig) {
		// The app's two HTML pages are its own build's entry points, not Storybook's.
		delete viteConfig.build?.rollupOptions?.input;
		return viteConfig;
	},
};

export default config;
