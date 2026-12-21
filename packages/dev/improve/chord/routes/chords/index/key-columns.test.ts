import { expect, test } from "bun:test";
import type { Chord } from "@chord/dev.improve.chord.lib.typeshare";
import { getKeyColumns } from "#key-columns";

const chord = (keys: string[], name: string) => ({ name, trigger: { keys } }) as unknown as Chord;
const base = {
  activeChords: [
    chord(["KeyG", "KeyD"], "Go down"),
    chord(["KeyG", "KeyU"], "Go up"),
    chord(["KeyX"], "First"),
    chord(["KeyX"], "Second"),
  ],
  hintSequences: [],
  hintDescription: () => undefined,
  rangeHints: [],
  commandPrefixTokens: [],
  defaultPlaceholderToken: undefined,
  quoteKeys: new Set<number>(),
  groupFreeTextFrom: undefined,
  sortTokens: (tokens: string[]) => tokens.toSorted(),
};
const shown = (columns: ReturnType<typeof getKeyColumns>) =>
  columns.map((column) => column.rows.map((row) => `${row.token}:${row.description}`));

test("each column offers only what still matches the keys before it", () => {
  expect(shown(getKeyColumns({ ...base, selectedTokens: ["G"], columnCount: 2 }))).toEqual([
    ["G:", "X:First"],
    ["D:Go down", "U:Go up"],
  ]);
});

test("an earlier count or config block shifts chords, not hints", () => {
  const columns = getKeyColumns({
    ...base,
    commandPrefixTokens: ["0", "3"],
    selectedTokens: ["0", "3", "G"],
    columnCount: 4,
    hintSequences: [{ tokens: ["0", "3", "G", "D"], description: "From a hint" }],
  });
  expect(shown(columns)).toEqual([["0:"], ["3:"], ["G:", "X:First"], ["D:From a hint", "U:Go up"]]);
});

test("keys with no continuation group into one keycap, up to a quote", () => {
  const columns = getKeyColumns({
    ...base,
    selectedTokens: ["G", "Q", "R", "'", "S"],
    columnCount: 6,
    groupFreeTextFrom: 0,
    quoteKeys: new Set([3, 4]),
  });
  expect(columns.map((column) => column.selectedLabel)).toEqual(["G", ["Q", "R"], "'", "S", undefined]);
});
