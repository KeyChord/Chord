import { useMutation, useQuery, useQueryClient } from "@chord/com.npmjs.tanstack__react-query";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import { Button } from "@chord/dev.improve.chord.components.ui.button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@chord/dev.improve.chord.components.ui.card";
import { Input } from "@chord/dev.improve.chord.components.ui.input";
import { errorMessage } from "@chord/dev.improve.chord.lib.state/query-client";
import { useState } from "react";

/** The folder's own name, which tells apart paths that are cut off. */
function folderName(path: string): string {
  return path.split(/[\\/]/).findLast(Boolean) ?? path;
}

export function LocalFoldersCard() {
  const [folderPath, setFolderPath] = useState("");
  const queryClient = useQueryClient();
  const refresh = () => queryClient.invalidateQueries({ queryKey: ["local-chord-folders"] });
  const addLocalChordFolderMutation = useMutation({
    mutationFn: (path: string) => taurpc.addLocalChordFolder(path),
    meta: { inlineError: true },
    onSuccess: async () => {
      setFolderPath("");
      await refresh();
    },
  });
  const pickLocalChordFolderMutation = useMutation({
    mutationFn: async () => {
      const path = await taurpc.pickLocalChordFolder();
      if (path) await taurpc.addLocalChordFolder(path);
    },
    meta: { inlineError: true },
    onSuccess: refresh,
  });
  // A failure shows as a toast. The list is read again either way: the folder may be gone from
  // it even though reloading the chords failed.
  const removeLocalChordFolderMutation = useMutation({
    mutationFn: (path: string) => taurpc.removeLocalChordFolder(path),
    onSettled: refresh,
  });
  const localFoldersQuery = useQuery({
    queryKey: ["local-chord-folders"],
    queryFn: taurpc.listLocalChordFolders,
  });
  const folders = localFoldersQuery.data ?? [];
  const isAdding = addLocalChordFolderMutation.isPending || pickLocalChordFolderMutation.isPending;
  const error = addLocalChordFolderMutation.error ?? pickLocalChordFolderMutation.error;

  return (
    <Card size="sm">
      <CardHeader>
        <CardTitle>Local Folders</CardTitle>
        <CardDescription>
          Chord loads these packages from where they are. After you edit one, choose Reload Chords
          from Chord’s menu bar icon.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-4 pt-0">
        <form
          className="flex flex-col gap-3 sm:flex-row"
          onSubmit={(event) => {
            event.preventDefault();
            if (!folderPath.trim() || isAdding) return;
            pickLocalChordFolderMutation.reset();
            addLocalChordFolderMutation.mutate(folderPath.trim());
          }}
        >
          <Input
            aria-label="Chords folder path"
            placeholder="/path/to/chords-folder"
            value={folderPath}
            onChange={(event) => {
              setFolderPath(event.target.value);
            }}
            autoComplete="off"
            spellCheck={false}
            disabled={isAdding}
          />
          <Button type="submit" disabled={isAdding || !folderPath.trim()}>
            {addLocalChordFolderMutation.isPending ? "Adding…" : "Add Folder"}
          </Button>
          <Button
            type="button"
            variant="outline"
            onClick={() => {
              addLocalChordFolderMutation.reset();
              pickLocalChordFolderMutation.mutate();
            }}
            disabled={isAdding}
          >
            {pickLocalChordFolderMutation.isPending ? "Adding…" : "Browse…"}
          </Button>
        </form>
        {error && (
          <p role="alert" className="text-sm text-destructive">
            Couldn’t add the folder: {errorMessage(error)}
          </p>
        )}

        {localFoldersQuery.isLoading ? (
          <p className="text-sm text-muted-foreground">Loading local folders…</p>
        ) : localFoldersQuery.isError ? (
          <div role="alert" className="flex items-center justify-between gap-3">
            <p className="text-sm text-destructive">
              Couldn’t load the local folders: {errorMessage(localFoldersQuery.error)}
            </p>
            <Button variant="outline" size="sm" onClick={() => localFoldersQuery.refetch()}>
              Try Again
            </Button>
          </div>
        ) : folders.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            No local folders added yet. Add one to load chords directly from disk.
          </p>
        ) : (
          <ul className="space-y-2">
            {folders.map((folder) => (
              <li
                key={folder}
                className="flex items-center justify-between gap-3 rounded-lg border bg-background/80 px-3 py-3"
              >
                <div className="min-w-0">
                  <p className="truncate font-medium">{folderName(folder)}</p>
                  <p className="truncate text-xs text-muted-foreground">{folder}</p>
                </div>
                <Button
                  variant="outline"
                  size="sm"
                  aria-label={`Remove ${folderName(folder)}`}
                  disabled={removeLocalChordFolderMutation.isPending}
                  onClick={() => {
                    removeLocalChordFolderMutation.mutate(folder);
                  }}
                >
                  {removeLocalChordFolderMutation.isPending &&
                  removeLocalChordFolderMutation.variables === folder
                    ? "Removing…"
                    : "Remove"}
                </Button>
              </li>
            ))}
          </ul>
        )}
      </CardContent>
    </Card>
  );
}
