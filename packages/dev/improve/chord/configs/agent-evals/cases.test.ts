import { expect, test } from "bun:test";
import { noNodeFiles } from "#cases";

test.each([
  ['import { mkdtemp, rm } from "node:fs/promises";', true],
  ['import { join } from "node:path";', true],
  ['import { readdirSync } from "node:fs";', true],
  ['import { mkdtempSync, writeFileSync } from "node:fs";', false],
  ['import {\n  existsSync,\n} from "node:fs";', false],
  ['import fs from "node:fs";', false],
  ['import { spawn } from "node:child_process";', false],
])("%s passes: %p", (source, passed) => {
  expect(noNodeFiles(source).passed).toBe(passed);
});
