import { useMutation } from "@chord/com.npmjs.tanstack__react-query";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import { Button } from "@chord/dev.improve.chord.components.ui.button";
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from "@chord/dev.improve.chord.components.ui.card";
import { StateQueries, usePermissionsState } from "@chord/dev.improve.chord.lib.state";
import { Check } from "lucide-react";

export function PermissionsCard() {
  const openAccessibilitySettingsMutation = useMutation({
    mutationFn: taurpc.openAccessibilitySettings,
  });

  return (
    <StateQueries queries={[usePermissionsState()]}>
      {(permissions) => (
        <Card size="sm">
          <CardHeader>
            <CardTitle>Permissions</CardTitle>
          </CardHeader>
          <CardContent className="preference-group">
            <div className="preference-row">
              <div className="min-w-0">
                <p className="preference-label">Accessibility</p>
                <p className="preference-description">
                  Lets Chord notice when you start a chord, and press keys for you.
                </p>
              </div>
              {permissions.isAccessibilityEnabled ? (
                // The shared Button drops `title`, so its wrapper carries the tooltip.
                <span className="flex shrink-0" title="Open Accessibility settings">
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    aria-label="Open Accessibility settings"
                    onClick={() => {
                      openAccessibilitySettingsMutation.mutate();
                    }}
                    disabled={openAccessibilitySettingsMutation.isPending}
                  >
                    <Check className="size-4 text-foreground" />
                    <span className="text-muted-foreground">Enabled</span>
                  </Button>
                </span>
              ) : (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  onClick={() => {
                    openAccessibilitySettingsMutation.mutate();
                  }}
                  disabled={openAccessibilitySettingsMutation.isPending}
                >
                  {openAccessibilitySettingsMutation.isPending ? "Requesting..." : "Grant"}
                </Button>
              )}
            </div>
          </CardContent>
        </Card>
      )}
    </StateQueries>
  );
}
