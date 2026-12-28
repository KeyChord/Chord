import { useMutation } from "@chord/com.npmjs.tanstack__react-query";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import { useAppUpdateState } from "@chord/dev.improve.chord.lib.state";
import { UpdateCardContent } from "#update-card-content";

export function UpdateCard() {
  const appUpdate = useAppUpdateState();
  const installUpdate = useMutation({ mutationFn: () => taurpc.installUpdate() });

  if (!appUpdate.data || appUpdate.data.status === "idle") {
    return null;
  }

  return (
    <UpdateCardContent
      update={appUpdate.data}
      onInstall={() => {
        installUpdate.mutate();
      }}
    />
  );
}
