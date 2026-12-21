import { expect, test } from "bun:test";
import { createDisplayRows, type LocalLogRow } from "#display-rows";

const entry = (id: number) => ({ id, level: "info" as const, message: `line ${id}` });
const local = (id: number, afterEntry: number): LocalLogRow => ({
  id,
  afterEntry,
  kind: "output",
  message: `output ${id}`,
});
const messages = (rows: ReturnType<typeof createDisplayRows>) =>
  rows.map((row) => (row.kind === "entry" ? row.entry.message : row.row.message));

test("a command's output stays after the entry it followed as old entries drop out", () => {
  const rows = [local(1, 3), local(2, 3)];
  expect(messages(createDisplayRows([1, 2, 3, 4].map(entry), rows))).toEqual([
    "line 1",
    "line 2",
    "line 3",
    "output 1",
    "output 2",
    "line 4",
  ]);
  expect(messages(createDisplayRows([3, 4, 5].map(entry), rows))).toEqual([
    "line 3",
    "output 1",
    "output 2",
    "line 4",
    "line 5",
  ]);
  // Its entry is gone, so it comes first; and with no entries at all it still shows.
  expect(messages(createDisplayRows([4, 5].map(entry), rows))[0]).toBe("output 1");
  expect(messages(createDisplayRows([], rows))).toEqual(["output 1", "output 2"]);
});

test("entries keep their key when older ones drop out", () => {
  const keys = (ids: number[]) => createDisplayRows(ids.map(entry), []).map((row) => row.key);
  expect(keys([1, 2, 3]).slice(1)).toEqual(keys([2, 3]));
});
