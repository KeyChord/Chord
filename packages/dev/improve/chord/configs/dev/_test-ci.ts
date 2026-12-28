#!/usr/bin/env bun

import { testCi } from "#test-ci";

await testCi({
  repository: "KeyChord/Chord",
  workflow: "test-ci.yaml",
  defaultBranch: "trunk",
  command: "bun packages/dev/improve/chord/configs/dev/_test-ci.ts",
  suites: {
    bun: { runner: "ubuntu-latest", minutes: 2, description: "the TypeScript tests" },
    "bun-macos": {
      runner: "macos-15",
      minutes: 3,
      description: "the TypeScript tests, with those that need macOS",
    },
    "instant-mode": {
      runner: "ubuntu-latest",
      minutes: 3,
      description: "the portable Rust tests of Instant Mode",
    },
    rust: {
      runner: "macos-15",
      minutes: 15,
      description: "the app's Rust tests, cargo test --lib",
    },
  },
  suiteOf: (test) => {
    if (/\.test\.tsx?$|^packages\//.test(test)) return "bun";
    return test.includes("::") ? "rust" : undefined;
  },
});
