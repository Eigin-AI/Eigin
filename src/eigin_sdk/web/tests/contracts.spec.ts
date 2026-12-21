import { expect, test } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  test.setTimeout(15_000);
  await page.goto("/tests/contracts.html");
  await page.waitForFunction(() => window.contracts !== undefined);
});

test("knowledge workspaces preserve graph and source contracts", async ({
  page,
}) => {
  await page.evaluate(() => window.contracts.knowledgeWorkspaceContract());
});

test("skill ranking accepts tagged vectors", async ({ page }) => {
  const hits = await page.evaluate(() => window.contracts.skillRanking());
  expect(hits).toEqual([{ id: "server", score: 0.6 }]);
});

test("initialization error preserves reason", async ({ page }) => {
  await page.evaluate(() =>
    window.contracts.initializationErrorPreservesReason(),
  );
});

test("pending success preserves value", async ({ page }) => {
  await page.evaluate(() => window.contracts.pendingSuccessPreservesValue());
});

test("pending failure preserves variant and payload", async ({ page }) => {
  await page.evaluate(() =>
    window.contracts.pendingFailurePreservesVariantAndPayload(),
  );
});

test("operations complete independently", async ({ page }) => {
  await page.evaluate(() => window.contracts.operationsCompleteIndependently());
});

test("diagnostic callbacks preserve context and privacy policy", async ({
  page,
}) => {
  await page.evaluate(() =>
    window.contracts.diagnostics.privacyAndContextSurviveCallbacks(),
  );
});

test("diagnostic delivery follows filtering, replacement, and clear", async ({
  page,
}) => {
  await page.evaluate(() =>
    window.contracts.diagnostics.filteringReplacementAndClearControlDelivery(),
  );
});

test("performance events preserve optional measurements", async ({ page }) => {
  await page.evaluate(() =>
    window.contracts.performanceEventsPreserveOptionalMeasurements(),
  );
});

test("tool execution wakes on host completion or deadline", async ({
  page,
}) => {
  await page.evaluate(() => window.contracts.toolDeadlinesSettleOnce());
});

test("prepares speech in the selected language", async ({ page }) => {
  await page.evaluate(() => window.contracts.spokenText());
});

test("Markdown conversion and truncation run in browser WASM", async ({
  page,
}) => {
  await page.evaluate(() => window.contracts.markdownConversion());
});

test("search parts keep their host provenance", async ({ page }) => {
  const { readFile } = await import("node:fs/promises");
  const fixture = await readFile(
    new URL(
      "../../crates/eigin_screening/tests/fixtures/tool-results/search.json",
      import.meta.url,
    ),
    "utf8",
  );
  const expected = JSON.parse(
    await readFile(
      new URL(
        "../../crates/eigin_screening/tests/fixtures/tool-results/search-parts.json",
        import.meta.url,
      ),
      "utf8",
    ),
  );
  expect(
    await page.evaluate(
      (content) => window.contracts.screening(content),
      fixture,
    ),
  ).toEqual(expected);
});
