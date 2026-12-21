import { afterEach, beforeEach, expect, test } from "bun:test";
import { renderToString } from "react-dom/server";
import { resetDraftStores, useDrafts } from "#drafts";

const isText = (value: unknown): value is string => typeof value === "string";
const previousWindow = globalThis.window;
let saved: Map<string, string>;

beforeEach(() => {
  saved = new Map();
  globalThis.window = {
    localStorage: {
      getItem: (key: string) => saved.get(key) ?? null,
      setItem: (key: string, value: string) => void saved.set(key, value),
      removeItem: (key: string) => void saved.delete(key),
    },
  } as unknown as Window & typeof globalThis;
  resetDraftStores();
});
afterEach(() => {
  globalThis.window = previousWindow;
});

type Drafts = ReturnType<typeof useDrafts<string>>;

function Page({ onRender }: { onRender: (drafts: Drafts) => void }) {
  onRender(useDrafts("files", isText));
  return null;
}

function open() {
  let drafts!: Drafts;
  renderToString(<Page onRender={(current) => (drafts = current)} />);
  return drafts;
}

test("a draft outlives its page and its window", () => {
  open()[1]("a", () => "edited");
  expect(open()[0]).toEqual({ a: "edited" });
  // A new window starts from storage.
  resetDraftStores();
  expect(open()[0]).toEqual({ a: "edited" });
});

test("null discards a draft, and unreadable ones are ignored", () => {
  open()[1]("a", () => "edited");
  open()[1]("a", (current) => (current === "edited" ? null : current));
  expect(open()[0]).toEqual({});
  expect(saved.size).toBe(0);
  saved.set("chord-drafts:files", '{"a": 1, "b": "kept"}');
  resetDraftStores();
  expect(open()[0]).toEqual({ b: "kept" });
  saved.set("chord-drafts:files", "{");
  resetDraftStores();
  expect(open()[0]).toEqual({});
});
