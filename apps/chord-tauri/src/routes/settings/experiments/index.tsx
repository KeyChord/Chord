import { SettingsExperimentsPage } from '@chord/dev.improve.chord.routes.settings.experiments.index';
import { createFileRoute } from '@tanstack/react-router';

export const Route = createFileRoute('/settings/experiments/')({
	component: SettingsExperimentsPage,
});
