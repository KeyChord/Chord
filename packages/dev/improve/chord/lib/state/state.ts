import type {
  AppModeState,
  AppPermissionsState,
  AppSettingsState,
  AppUpdateState,
  ChordInputState,
  ChordExecutionState,
  ChordMacrosState,
  ChordPackageManagerState,
  ChordPackageStoreState,
  ChordPanelState,
  DesktopAppManagerState,
  FrontmostState,
  GitReposState,
  KeyboardState,
} from "@chord/dev.improve.chord.lib.typeshare";
import { useQuery, useQueryClient } from "@chord/com.npmjs.tanstack__react-query";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import { listen } from "@tauri-apps/api/event";
import { DEFAULT_ACTIVATION_KEYS } from "#activation-keys";
import { createStateQuery } from "#state-query";

export interface TauriStates {
  "app-mode": AppModeState;
  "app-update": AppUpdateState;
  keyboard: KeyboardState;
  "chord-panel": ChordPanelState;
  "chord-input": ChordInputState;
  "chord-execution": ChordExecutionState;
  "chord-macros": ChordMacrosState;
  settings: AppSettingsState;
  permissions: AppPermissionsState;
  "git-repos": GitReposState;
  frontmost: FrontmostState;
  "chord-package-manager": ChordPackageManagerState;
  "desktop-app-manager": DesktopAppManagerState;
  "chord-package-store": ChordPackageStoreState;
}

/** The query that holds one state, as `{ [stateId]: state }`. */
export function stateQueryKey(stateId: keyof TauriStates) {
  return [`tauri-state:${stateId}`] as const;
}

/**
 * Each state is read and followed on its own, only while something shows it. Together they
 * include every loaded package, and the input buffer, which changes with each key.
 */
function createUseTauriState<K extends keyof TauriStates>(stateId: K) {
  type State = Pick<TauriStates, K>;
  const stateQuery = createStateQuery<State>({
    key: stateQueryKey(stateId)[0],
    stateIds: [stateId],
    read: async () => JSON.parse(await taurpc.getStates([stateId])) as State,
    subscribe: (id, onChange) => listen(`state:${id}`, (event) => onChange(event.payload)),
  });
  const select = (states: State) => states[stateId];
  return function useTauriState() {
    const client = useQueryClient();
    return useQuery({ ...stateQuery(client), select });
  };
}

export const useAppUpdateState = createUseTauriState("app-update");
export const useKeyboardState = createUseTauriState("keyboard");
export const useChordPanelState = createUseTauriState("chord-panel");
export const useChordInputState = createUseTauriState("chord-input");
export const useChordExecutionState = createUseTauriState("chord-execution");
export const useChordMacrosState = createUseTauriState("chord-macros");
export const useSettingsState = createUseTauriState("settings");
export const usePermissionsState = createUseTauriState("permissions");
export const useGitRepoStoreState = createUseTauriState("git-repos");
export const useFrontmostState = createUseTauriState("frontmost");
export const useChordPackageManagerState = createUseTauriState("chord-package-manager");
export const useDesktopAppManagerState = createUseTauriState("desktop-app-manager");
export const useChordPackageStoreState = createUseTauriState("chord-package-store");

export function useActivationKeys() {
  return useSettingsState().data?.activationKeys ?? DEFAULT_ACTIVATION_KEYS;
}
