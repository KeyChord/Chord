export interface LogMatch {
  /** Where it starts in its row's message. */
  offset: number;
  rowKey: string;
  /** Where it starts in the whole log, whose rows are joined by line breaks. */
  start: number;
}

/** Lowercases without moving any character: "İ" alone would become two code units. */
function foldCase(text: string) {
  const lower = text.toLocaleLowerCase();
  return lower.length === text.length
    ? lower
    : Array.from(text, (char) => char.toLocaleLowerCase().slice(0, char.length)).join("");
}

/** Where `query` starts in `text`, ignoring case; every match is as long as `query`. */
export function matchOffsets(text: string, query: string, limit: number) {
  const offsets: number[] = [];
  if (!query) {
    return offsets;
  }
  const haystack = foldCase(text);
  const needle = foldCase(query);
  let index = haystack.indexOf(needle);
  while (index !== -1 && offsets.length < limit) {
    offsets.push(index);
    index = haystack.indexOf(needle, index + needle.length);
  }
  return offsets;
}

export function findMatches(
  rows: { key: string; message: string }[],
  query: string,
  limit: number,
): LogMatch[] {
  const matches: LogMatch[] = [];
  let rowStart = 0;
  for (const { key, message } of rows) {
    for (const offset of matchOffsets(message, query, limit - matches.length)) {
      matches.push({ offset, rowKey: key, start: rowStart + offset });
    }
    rowStart += message.length + 1;
  }
  return matches;
}

/** The selected match's place in `matches`, or -1 when there is none or its row is gone. */
export function matchPosition(matches: LogMatch[], selected: LogMatch | null) {
  return matches.findIndex(
    (match) => match.rowKey === selected?.rowKey && match.offset === selected.offset,
  );
}
