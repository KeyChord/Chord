import { expect, test } from "bun:test";
import { findMatches, matchPosition } from "#log-search";

const find = (rows: { key: string; message: string }[], query: string) =>
  findMatches(rows, query, 100);

test("matches after a letter whose lowercase form is longer keep their place", () => {
  const rows = [
    { key: "a", message: "İ Error, error" },
    { key: "b", message: "an ERROR" },
  ];
  const text = rows.map((row) => row.message).join("\n");
  expect(find(rows, "error").map(({ start }) => text.slice(start, start + "error".length))).toEqual(
    ["Error", "error", "ERROR"],
  );
});

test("the selected match is followed as rows come and go, and is dropped with its row", () => {
  const rows = ["a", "b", "c"].map((key) => ({ key, message: "error" }));
  const selected = find(rows, "error")[2];
  expect(matchPosition(find(rows, "error"), selected)).toBe(2);
  expect(matchPosition(find(rows.slice(1), "error"), selected)).toBe(1);
  const later = ["d", "e"].map((key) => ({ key, message: "error" }));
  expect(matchPosition(find(later, "error"), selected)).toBe(-1);
});
