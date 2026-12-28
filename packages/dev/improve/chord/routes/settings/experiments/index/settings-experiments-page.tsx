import { useMutation } from "@chord/com.npmjs.tanstack__react-query";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from "@chord/dev.improve.chord.components.ui.card";
import { SettingSwitchRow } from "@chord/dev.improve.chord.components.ui.switch";
import { useSettingsState } from "@chord/dev.improve.chord.lib.state";

export function SettingsExperimentsPage() {
  return (
    <div className="preferences-page space-y-[18px]">
      <UpdatesCard />
    </div>
  );
}

function UpdatesCard() {
  const settings = useSettingsState();
  const save = useMutation({ mutationFn: taurpc.setBetaUpdatesEnabled });
  const enabled =
    save.isPending && save.variables !== undefined
      ? save.variables
      : settings.data?.betaUpdatesEnabled === true;

  return (
    <Card size="sm">
      <CardHeader>
        <CardTitle>Updates</CardTitle>
      </CardHeader>
      <CardContent className="pt-0">
        <div className="preference-group">
          <SettingSwitchRow
            id="beta-updates"
            label="Beta updates"
            description="Get new versions before they're released to everyone. Betas may have bugs. Turn this off to wait for the next stable release."
            checked={enabled}
            disabled={settings.data === undefined || save.isPending}
            onCheckedChange={(checked) => {
              save.mutate(checked);
            }}
          />
        </div>
      </CardContent>
    </Card>
  );
}
