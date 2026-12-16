import type { Meta, StoryObj } from '@storybook/react-vite';
import { AppAt } from './app.tsx';
import { backend } from './backend/parameters.ts';
import { safari } from './backend/chords.ts';

const meta = {
	title: 'Settings',
	component: AppAt,
	render: ({ path }) => <AppAt key={path} path={path} />,
} satisfies Meta<typeof AppAt>;

export default meta;
type Story = StoryObj<typeof meta>;

export const General: Story = { args: { path: '/settings/general' } };
export const Chords: Story = { args: { path: '/settings/chords' } };
export const Macros: Story = { args: { path: '/settings/macros' } };
export const GlobalShortcuts: Story = { args: { path: '/settings/global-shortcuts' } };
export const CommandLine: Story = { args: { path: '/settings/command-line' } };
export const Log: Story = { args: { path: '/settings/log' } };
export const Experiments: Story = { args: { path: '/settings/experiments' } };
export const DangerZone: Story = { args: { path: '/settings/danger' } };

export const UpdateAvailable: Story = {
	args: { path: '/settings/general' },
	parameters: backend({ states: { 'app-update': { status: 'available', update: { version: '0.5.0' } } } }),
};

export const UpdateDownloading: Story = {
	args: { path: '/settings/general' },
	parameters: backend({ states: { 'app-update': { status: 'downloading', update: { version: '0.5.0', percent: 42 } } } }),
};

export const AccessibilityMissing: Story = {
	args: { path: '/settings/general' },
	parameters: backend({ states: { permissions: { isAccessibilityEnabled: false, isAutostartEnabled: false } } }),
};

export const PackageErrors: Story = {
	args: { path: '/settings/chords' },
	parameters: backend({
		states: {
			'chord-package-manager': {
				errors: { [safari.name]: ['chords/com/apple/Safari/macos.toml: unknown shortcut key "cmd+shfit+n" in wp'] },
			},
		},
	}),
};

export const ThirdPartyApproval: Story = {
	args: { path: '/settings/chords' },
	parameters: backend({
		states: {
			'chord-package-manager': {
				thirdPartyPackages: [{
					name: '@someone/chords-figma',
					path: '/Users/me/.chord/packages/@someone/chords-figma',
					identity: '/Users/me/.chord/packages/@someone/chords-figma',
					approved: false,
				}],
			},
		},
	}),
};

export const PackageUpdateCheckFailed: Story = {
	args: { path: '/settings/chords' },
	parameters: backend({
		states: {
			'git-repos': { updateCheck: { checking: false, checkedAt: Date.UTC(2026, 11, 15, 9), failed: [safari.name] } },
		},
	}),
};

export const NoMacros: Story = {
	args: { path: '/settings/macros' },
	parameters: backend({ states: { 'chord-macros': { entries: [] } } }),
};

export const CliNotInstalled: Story = {
	name: 'CLI Not Installed',
	args: { path: '/settings/command-line' },
	parameters: backend({ states: { settings: { isCliInstalled: false } } }),
};

export const Onboarding: Story = {
	args: { path: '/onboarding' },
	parameters: backend({ states: { settings: { isOnboardingComplete: false } } }),
};

export const OnboardingFromDiskImage: Story = {
	args: { path: '/onboarding' },
	parameters: backend({
		states: { settings: { isOnboardingComplete: false } },
		procedures: { getOnboardingInfo: () => ({ needsMoveToApplications: true, accessibilityPaneName: 'Privacy & Security' }) },
	}),
};
