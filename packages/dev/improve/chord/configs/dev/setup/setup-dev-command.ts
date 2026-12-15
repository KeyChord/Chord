import { defineCommand } from "@chord/com.npmjs.citty-universal";
import { setupDev } from "#setup-dev";

/** `vpx _setup-dev`: build, sign, install and open a development build of Chord. */
export const setupDevCommand = defineCommand({
  meta: {
    name: "_setup-dev",
    description:
      "Build a development app of this checkout, sign it, install it in ~/Applications and open it. On a fresh clone, run ./setup-dev.sh instead.",
  },
  args: {
    check: {
      type: "boolean",
      description: "Report what is set up and what is missing; change nothing",
    },
    json: { type: "boolean", description: "Print one JSON event per line, for Chord's Settings" },
    launch: {
      type: "boolean",
      default: true,
      description: "Open the app once it is installed",
      negativeDescription: "Install without opening",
    },
    optimized: {
      type: "boolean",
      description: "Build with optimizations: slower to build, faster to use",
    },
    signing: {
      type: "enum",
      options: ["auto", "self-signed"],
      default: "auto",
      description: "auto uses an Apple Development identity when there is one",
    },
    variant: {
      type: "string",
      description: "Install a separate app, `Chord (Development <variant>)`, with its own settings",
    },
  },
  async run({ args }) {
    const ok = await setupDev({
      check: Boolean(args.check),
      json: Boolean(args.json),
      launch: args.launch !== false,
      optimized: Boolean(args.optimized),
      signing: args.signing === "self-signed" ? "self-signed" : "auto",
      variant: args.variant || undefined,
    });
    if (!ok) process.exitCode = 1;
  },
});
