import { QueryClient, QueryClientProvider } from '@chord/com.npmjs.tanstack__react-query';
import { panelFontStyles } from '@chord/dev.improve.chord.lib.state/panel-preferences';
import { ChordLayout } from '@chord/dev.improve.chord.lib.typeshare';
import { ChordsPage } from '@chord/dev.improve.chord.routes.chords.index';
import { practiceKeyCodes } from '@chord/dev.improve.chord.routes.settings.onboarding.index';
import type { Meta, StoryObj } from '@storybook/react-vite';
import { useState } from 'react';
import { backend } from './backend/parameters.ts';

/** The Hint Panel over a desktop, as its own page draws it, with its own query client. */
function HintPanel() {
	const [client] = useState(() => new QueryClient());
	return (
		<div className="relative h-screen w-screen overflow-hidden bg-[linear-gradient(135deg,#5b7fa6,#c9a0b8)]">
			<style>{panelFontStyles()}</style>
			<QueryClientProvider client={client}>
				<ChordsPage />
			</QueryClientProvider>
		</div>
	);
}

const meta = {
	title: 'Hint Panel',
	component: HintPanel,
	globals: { viewport: { value: 'screen', isRotated: false } },
} satisfies Meta<typeof HintPanel>;

export default meta;
type Story = StoryObj<typeof meta>;

const typing = (keys: string) => ({ input: practiceKeyCodes(keys), quotes: [], inserting: false, blocks: [], openBlock: false });

export const Sidebar: Story = {};

export const Typing: Story = {
	parameters: backend({ states: { 'chord-input': typing('t') } }),
};

export const Failed: Story = {
	parameters: backend({
		states: {
			'chord-input': {
				selectedInputEvent: { input: practiceKeyCodes('tx'), quotes: [] },
				error: 'no chord matches tx',
			},
		},
	}),
};

export const GlobalChords: Story = {
	parameters: backend({ states: { 'chord-input': typing('=o') } }),
};

/** Backslash starts an escape: a macro, an arrow or Enter. */
export const Escapes: Story = {
	parameters: backend({ states: { 'chord-input': typing('\\') } }),
};

export const FilePicker: Story = {
	parameters: backend({ states: { frontmost: { frontmostAppBundleId: 'com.apple.Safari', filePickerActive: true } } }),
};

export const Floating: Story = {
	parameters: backend({ states: { 'chord-panel': { layout: ChordLayout.FloatingBottom } } }),
};

export const FloatingTyping: Story = {
	parameters: backend({
		states: {
			'chord-panel': { layout: ChordLayout.FloatingBottom },
			'chord-input': typing('t'),
		},
	}),
};

export const InstantMode: Story = {
	parameters: backend({
		states: {
			'chord-input': { ...typing('=ov'), blocks: [2], instantMode: true },
		},
	}),
};

export const RunningLoop: Story = {
	parameters: backend({
		states: {
			'chord-execution': { loops: [{ id: 1, input: '=ovu' }], metaCommands: [], haltLoopTemplate: '0h{id}' },
		},
	}),
};
