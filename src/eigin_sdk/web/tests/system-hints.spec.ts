import { expect, test } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  await page.goto("/tests/system-hints.html");
  await page.waitForFunction(() => typeof window.hintTests === "object");
});

test("partial hosts assemble hints and retain session state", async ({
  page,
}) => {
  const result = await page.evaluate(() => window.hintTests.partial());
  expect(result.first).toBe(
    "<system_hint>\n## Language\n\nThe user prefers you speak in Danish.\n\n## Interaction mode\n\nThe user is in text chat. You may use formatting, markdown, lists, and code blocks as appropriate.\n</system_hint>",
  );
  expect(result.second).toContain("User is in text chat.\n</system_hint>");
});

test("host fixtures hydrate knowledge and select skill fallback", async ({
  page,
}) => {
  const result = await page.evaluate(() =>
    window.hintTests.knowledgeAndSkills(),
  );
  expect(result.full).toContain("## Available skills");
  expect(result.full).toContain("Mail (`mail`): Find messages.");
  expect(result.full).toContain("- **actor.alice** — Alice");
  expect(result.small).toBe(
    "<system_hint>\n## Related knowledge\n\n- Alice\n</system_hint>",
  );
});

test("abort cancels suspended host reads and releases the composer", async ({
  page,
}) => {
  expect(await page.evaluate(() => window.hintTests.cancellation())).toEqual({
    rejected: true,
    cancelled: true,
    next: undefined,
  });
});

test("shared language processing covers locale lists and complex scripts", async ({
  page,
}) => {
  await page.goto("/tests/system-hints.html");
  const result = await page.evaluate(() => window.hintTests.languages());
  expect(result.english).toContain("Mail and Calendar");
  expect(result.danish).toContain("Mail og Calendar");
  expect(result.japanese).toContain("actor.japanese");
  expect(result.thai).toContain("actor.thai");
  expect(result.queries[0]).toEqual(["Dr.", "Smith left.", "Café.", "Next!"]);
  expect(result.queries[1]).toEqual(["Hr.", "Jensen gik.", "Æbler?", "Ja!"]);
});

test("typed roles preserve custom values and exact user matching", async ({
  page,
}) => {
  expect(await page.evaluate(() => window.hintTests.roles())).toEqual({
    reads: 1,
    custom: ["provider:critic", "User"],
  });
});

test("typed hints own tags and empty values contribute no messages", async ({
  page,
}) => {
  await page.goto("/tests/system-hints.html");
  const result = await page.evaluate(() => window.hintTests.typedHint());
  expect(result.content).toBe("<system_hint>\none\n\ntwo\n</system_hint>");
  expect(result.empty).toBe(0);
});

test("effects retry contention and receive cancellation independently of reads", async ({
  page,
}) => {
  await page.goto("/tests/system-hints.html");
  const result = await page.evaluate(() => window.hintTests.effects());
  expect(result.recorded.reads).toBe(3);
  expect(result.recorded.effects).toBe(3);
  expect(result.recorded.hint).toContain("## Other guidance\n\n");
  expect(result.cancelled && result.rejected && result.released).toBe(true);
});
