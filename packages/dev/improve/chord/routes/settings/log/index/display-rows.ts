import type { AppLogEntry } from "@chord/dev.improve.chord.routes.settings._components.log-stream";

export type LocalRowKind = "command" | "divider" | "error" | "output";

export interface LocalLogRow {
  /** The ID of the log entry it follows, or 0 for none. */
  afterEntry: number;
  id: number;
  kind: LocalRowKind;
  message: string;
}

type DisplayRow =
  | { entry: AppLogEntry; key: string; kind: "entry" }
  | { key: string; kind: "local"; row: LocalLogRow };

/** Puts each command and its output after the entry it followed, or first once that is gone. */
export function createDisplayRows(entries: AppLogEntry[], localRows: LocalLogRow[]): DisplayRow[] {
  const rows: DisplayRow[] = [];
  const waiting = localRows.toSorted((a, b) => a.afterEntry - b.afterEntry || a.id - b.id);
  let next = 0;
  const addLocalRowsBefore = (entryId: number) => {
    for (; next < waiting.length && waiting[next]!.afterEntry < entryId; next += 1) {
      const row = waiting[next]!;
      rows.push({ key: `local-${row.id}`, kind: "local", row });
    }
  };
  for (const entry of entries) {
    addLocalRowsBefore(entry.id);
    rows.push({ entry, key: `entry-${entry.id}`, kind: "entry" });
  }
  addLocalRowsBefore(Infinity);
  return rows;
}
