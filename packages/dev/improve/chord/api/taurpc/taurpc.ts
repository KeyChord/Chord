import type {
	ChordsFileProblem,
	GlobalShortcutMappingInfo,
	InstalledApp,
	PersonalPackageFiles,
	PersonalPackages,
	Router,
} from '#bindings';
import {
	createTauRPCProxy,

} from '#bindings';

export const taurpc = createTauRPCProxy();

export type {
	ChordsFileProblem,
	GlobalShortcutMappingInfo,
	InstalledApp,
	PersonalPackageFiles,
	PersonalPackages,
	Router,
};
