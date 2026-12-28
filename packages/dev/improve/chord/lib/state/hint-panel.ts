import type { HintPanelState } from "@chord/dev.improve.chord.lib.typeshare";
import { useQuery, useQueryClient } from "@chord/com.npmjs.tanstack__react-query";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import { listen } from "@tauri-apps/api/event";
import type { TauriStates } from "#state";
import { createStateQuery } from "#state-query";

/** The states the Hint Panel draws from. It reads and follows only these. */
export interface HintPanelStates extends Pick<
  TauriStates,
  "chord-input" | "chord-panel" | "frontmost" | "chord-execution" | "chord-macros" | "settings"
> {
  "hint-panel": HintPanelState;
}

const stateIds = [
  "chord-input",
  "chord-panel",
  "frontmost",
  "hint-panel",
  "chord-execution",
  "chord-macros",
  "settings",
] as const satisfies readonly (keyof HintPanelStates)[];

const stateQuery = createStateQuery<HintPanelStates>({
  key: "hint-panel-states",
  stateIds,
  read: async () => JSON.parse(await taurpc.getStates([...stateIds])) as HintPanelStates,
  subscribe: (id, onChange) => listen(`state:${id}`, (event) => onChange(event.payload)),
});

export function useHintPanelState<K extends keyof HintPanelStates>(stateId: K) {
  const client = useQueryClient();
  return useQuery({
    ...stateQuery(client),
    select: (states: HintPanelStates) => states[stateId],
  });
}
