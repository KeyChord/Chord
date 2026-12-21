import { afterEach, expect, test } from "bun:test";
import { MutationObserver, onlineManager } from "@chord/com.npmjs.tanstack__react-query";
import { createQueryClient, errorMessage } from "#query-client";

afterEach(() => onlineManager.setOnline(true));

test("actions run while the Mac is offline", async () => {
  onlineManager.setOnline(false);
  const client = createQueryClient();
  const observer = new MutationObserver(client, { mutationFn: async () => "saved" });
  expect(await observer.mutate()).toBe("saved");
});

test("a failure is reported once: by the client, or by a mutation that shows its own", async () => {
  const reported: unknown[] = [];
  const client = createQueryClient({ onMutationError: (error) => reported.push(error) });
  const fail = { mutationFn: async () => Promise.reject({ Message: "disk full" }) };
  await new MutationObserver(client, fail).mutate().catch(() => {});
  await new MutationObserver(client, { ...fail, meta: { inlineError: true } }).mutate().catch(() => {});
  expect(reported.map((error) => errorMessage(error))).toEqual(["disk full"]);
});

test("reads the message of every kind of error", () => {
  expect(errorMessage("plain")).toBe("plain");
  expect(errorMessage(new Error("thrown"))).toBe("thrown");
  expect(errorMessage({}, "fallback")).toBe("fallback");
});
