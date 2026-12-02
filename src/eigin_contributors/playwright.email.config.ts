import { defineConfig } from "@playwright/test";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import base from "./playwright.config.ts";

const log =
  process.env.EMAIL_TEST_LOG ??
  join(
    mkdtempSync(join(tmpdir(), "contributor-email-test-")),
    "requests.jsonl",
  );
if (!process.env.EMAIL_TEST_LOG) writeFileSync(log, "");
process.env.EMAIL_TEST_LOG = log;
const server = base.webServer;
if (!server || Array.isArray(server))
  throw new Error("Expected one test server");
export default defineConfig({
  ...base,
  testMatch: "**/messages-send.spec.ts",
  webServer: {
    ...server,
    env: { ...server.env, EMAIL_TEST_LOG: log },
  },
});
