import { useMutation } from "@chord/com.npmjs.tanstack__react-query";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@chord/dev.improve.chord.components.ui.card";
import { Label } from "@chord/dev.improve.chord.components.ui.label";
import { Switch } from "@chord/dev.improve.chord.components.ui.switch";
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
        <CardDescription>Which releases Chord offers when it checks for updates.</CardDescription>
      </CardHeader>
      <CardContent className="pt-0">
        <div className="preference-group">
          <div className="preference-row">
            <div className="min-w-0 flex-1">
              <Label htmlFor="beta-updates" className="preference-label">
                Beta updates
              </Label>
              <p id="beta-updates-description" className="preference-description">
                Get new versions before they're released to everyone. Betas may have bugs. Turn
                this off to wait for the next stable release.
              </p>
            </div>
            <Switch
              id="beta-updates"
              aria-label="Beta updates"
              aria-describedby="beta-updates-description"
              checked={enabled}
              disabled={settings.data === undefined || save.isPending}
              onCheckedChange={(checked) => {
                save.mutate(checked);
              }}
            />
          </div>
        </div>
      </CardContent>
    </Card>
  );
}
