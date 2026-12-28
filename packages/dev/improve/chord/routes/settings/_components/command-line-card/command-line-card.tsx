import { useMutation, useQuery } from "@chord/com.npmjs.tanstack__react-query";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import { Button } from "@chord/dev.improve.chord.components.ui.button";
import { Card, CardContent } from "@chord/dev.improve.chord.components.ui.card";
import {
  desktopPlatform,
  StateQueries,
  useSettingsState,
} from "@chord/dev.improve.chord.lib.state";
import { errorMessage } from "@chord/dev.improve.chord.lib.state/query-client";

export function CommandLineCard() {
  const install = useMutation({ mutationFn: taurpc.installCli, meta: { inlineError: true } });
  // Updates the settings state; the command may be added or removed outside Chord.
  const refresh = useQuery({
    queryKey: ["cli-installation"],
    queryFn: async () => {
      await taurpc.refreshCliInstallation();
      return true;
    },
  });
  const error = install.error ?? refresh.error;

  return (
    <StateQueries queries={[useSettingsState()]}>
      {({ cliCommand, isCliInstalled }) => (
        <Card size="sm">
          {/* The page header already names and explains this page. */}
          <CardContent className="preference-group">
            <div className="preference-row">
              <div className="min-w-0 flex-1">
                <p className="preference-label">Terminal command</p>
                <p className="preference-description">
                  Run chords and scripts with <code>{cliCommand}</code>.
                </p>
              </div>
              <Button
                variant="outline"
                disabled={isCliInstalled || install.isPending || refresh.isPending}
                onClick={() => install.mutate()}
              >
                {install.isPending
                  ? "Installing…"
                  : isCliInstalled
                    ? "Installed"
                    : "Install command…"}
              </Button>
            </div>
            <div className="preference-note">
              <p>
                {desktopPlatform === "macos" ? (
                  <>
                    Installs <code>/usr/local/bin/{cliCommand}</code>. macOS may ask for your
                    administrator password.
                  </>
                ) : desktopPlatform === "linux" ? (
                  <>
                    Installs <code>~/.local/bin/{cliCommand}</code>.
                  </>
                ) : (
                  <>
                    Installs <code>{cliCommand}.cmd</code> in your WindowsApps folder.
                  </>
                )}
              </p>
              {isCliInstalled && (
                <p role="status" className="mt-1">
                  Run <code>{cliCommand} --help</code> to get started. Make sure{" "}
                  {desktopPlatform === "windows" ? (
                    "your WindowsApps folder"
                  ) : (
                    <code>{desktopPlatform === "macos" ? "/usr/local/bin" : "~/.local/bin"}</code>
                  )}{" "}
                  is in your shell’s PATH.
                </p>
              )}
              {error && (
                <p role="alert" className="mt-2 text-destructive">
                  {errorMessage(error)}
                </p>
              )}
            </div>
          </CardContent>
        </Card>
      )}
    </StateQueries>
  );
}
