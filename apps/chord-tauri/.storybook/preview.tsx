import { queryClient } from '@chord/dev.improve.chord.routes';
import type { Decorator, Preview } from '@storybook/react-vite';
import { type BackendParameters, loadBackend } from '../stories/backend/backend.ts';
import '../src/global.css';
import './preview.css';

// Tauri's APIs need the stand-in backend before any page asks for its window.
loadBackend();

/** Light or Dark, applied the way Settings applies the appearance. */
const withAppearance: Decorator = (Story, { globals }) => {
	const isDark = globals.appearance === 'dark';
	const root = document.documentElement;
	root.classList.toggle('dark', isDark);
	root.dataset.theme = isDark ? 'dark' : 'light';
	root.style.colorScheme = isDark ? 'dark' : 'light';
	return <Story />;
};

const preview: Preview = {
	globalTypes: {
		appearance: {
			description: 'Appearance',
			toolbar: {
				title: 'Appearance',
				icon: 'mirror',
				items: [
					{ value: 'light', title: 'Light' },
					{ value: 'dark', title: 'Dark' },
				],
				dynamicTitle: true,
			},
		},
	},
	initialGlobals: {
		appearance: 'light',
		viewport: { value: 'settings', isRotated: false },
	},
	parameters: {
		layout: 'fullscreen',
		viewport: {
			options: {
				settings: { name: 'Settings window', styles: { width: '920px', height: '760px' }, type: 'desktop' },
				settingsMinimum: { name: 'Settings window, smallest', styles: { width: '760px', height: '620px' }, type: 'desktop' },
				screen: { name: 'MacBook Air screen', styles: { width: '1470px', height: '956px' }, type: 'desktop' },
			},
		},
	},
	decorators: [withAppearance],
	beforeEach({ parameters }) {
		loadBackend(parameters.backend as BackendParameters | undefined);
		// Pages share one query client, which would otherwise keep the last story's answers.
		queryClient.clear();
	},
};

export default preview;
