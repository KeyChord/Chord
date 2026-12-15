#!/usr/bin/env bun
import { runMain } from "@chord/com.npmjs.citty-universal";
import { setupDevCommand } from "#setup-dev-command";

await runMain(setupDevCommand);
