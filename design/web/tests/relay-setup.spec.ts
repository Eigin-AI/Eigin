import { expect, test } from "@playwright/test";

test("credits lead to a separate profile choice", async ({ page }) => {
  await page.goto("/#/screens/relay-onboarding");
  const phone = page.locator(".device-viewport");
  await phone.getByRole("button", { name: "Get credits", exact: true }).click();
  await phone.getByRole("button", { name: /500 credits/ }).click();
  await expect(phone.getByRole("button", { name: /^Go European/ })).toBeVisible();
  await phone.getByRole("button", { name: /^Claude/ }).click();
  await expect(phone.getByRole("textbox")).toBeVisible();
  await expect(phone.getByText("Connect your own provider")).toHaveCount(0);
});

for (const outcome of ["cancelled", "pending", "failed"]) {
  test(`${outcome} purchase stays recoverable`, async ({ page }) => {
    await page.goto("/#/screens/relay-onboarding");
    await page.locator(".device-picker").getByRole("radio", { name: outcome, exact: true }).click();
    const phone = page.locator(".device-viewport");
    await phone.getByRole("button", { name: "Get credits", exact: true }).click();
    await phone.getByRole("button", { name: /500 credits/ }).click();
    await expect(phone.getByRole("button", { name: /^Go European/ })).toHaveCount(0);
    await expect(phone.getByRole("dialog")).toBeVisible();
    await phone.getByRole("button", { name: "Restore credits" }).click();
    await phone.getByRole("button", { name: "Continue", exact: true }).click();
    await expect(phone.getByRole("button", { name: /^Go European/ })).toBeVisible();
  });
}

test("partial catalog omits unavailable families", async ({ page }) => {
  await page.goto("/#/screens/relay-profiles");
  await page
    .locator(".device-picker")
    .getByRole("radio", { name: "European only", exact: true })
    .click();
  const phone = page.locator(".device-viewport");
  await expect(phone.getByRole("button", { name: /^Claude/ })).toHaveCount(0);
  await expect(phone.getByRole("button", { name: /^Go European/ })).toBeVisible();
  await expect(phone.getByRole("button", { name: /^ChatGPT/ })).toHaveCount(0);
  await expect(phone.getByRole("button", { name: "Back", exact: true })).toHaveCount(0);
});

test("profile changes apply immediately without changing credits", async ({ page }) => {
  await page.goto("/#/screens/eigin-provider");
  const phone = page.locator(".device-viewport");
  await phone.getByRole("button", { name: /^AI preference/ }).click();
  await phone.getByRole("radio", { name: "Claude", exact: true }).click();
  await expect(phone.getByRole("button", { name: /^AI preference/ })).toContainText("Claude");
  await expect(phone.getByText("480", { exact: true })).toBeVisible();
});

test("offline download returns to credits without bypassing setup", async ({ page }) => {
  await page.goto("/#/screens/relay-onboarding");
  const phone = page.locator(".device-viewport");
  await expect(phone.getByRole("button", { name: "Restore credits" })).toHaveCount(0);
  await phone.getByRole("button", { name: "Use Eigin offline" }).click();
  await expect(phone.getByText(/still need credits/)).toBeVisible();
  await phone.getByRole("button", { name: "Download", exact: true }).click();
  await phone.getByRole("button", { name: "Back to setup" }).click();
  await expect(phone.getByRole("button", { name: "Get credits", exact: true })).toBeVisible();
  await expect(phone.getByRole("button", { name: /^Go European/ })).toHaveCount(0);
});

test("three profile cards are swipeable with European first", async ({ page }) => {
  await page.goto("/#/screens/relay-profiles");
  const phone = page.locator(".device-viewport");
  await expect(phone.getByRole("button", { name: /^Go European/ })).toBeVisible();
  await expect(phone.getByRole("button", { name: /^Gemini/ })).toHaveCount(0);
  const carousel = phone.locator(".carousel");
  await expect.poll(() => carousel.evaluate((el) => el.scrollWidth > el.clientWidth)).toBe(true);
  await phone.getByRole("button", { name: /^ChatGPT/ }).scrollIntoViewIfNeeded();
  await expect.poll(() => carousel.evaluate((el) => el.scrollLeft)).toBeGreaterThan(0);
  await phone.getByRole("button", { name: /^ChatGPT/ }).click();
  await expect(phone.getByRole("textbox")).toBeVisible();
});

test("existing credits lead forward without an offline or credits back action", async ({
  page,
}) => {
  await page.goto("/#/screens/relay-onboarding");
  await page
    .locator(".device-picker")
    .getByRole("radio", { name: "has credits", exact: true })
    .click();
  const phone = page.locator(".device-viewport");
  await expect(phone.getByRole("button", { name: "Use Eigin offline" })).toHaveCount(0);
  await expect(phone.getByText("You have 480 credits")).toBeVisible();
  await phone.getByRole("button", { name: "Continue", exact: true }).click();
  await expect(phone.getByRole("button", { name: /^Go European/ })).toBeVisible();
  await expect(phone.getByRole("button", { name: "Back", exact: true })).toHaveCount(0);
});

test("privacy details open without choosing a profile", async ({ page }) => {
  await page.goto("/#/screens/relay-profiles");
  const phone = page.locator(".device-viewport");
  await phone.getByRole("button", { name: "Private by design", exact: true }).click();
  const sheet = phone.getByRole("dialog");
  await expect(sheet.getByText("Cloud providers don’t keep your chats.")).toBeVisible();
  await expect(sheet.getByText("Your chats aren’t used to train AI models.")).toBeVisible();
  await sheet.getByRole("button", { name: "Dismiss", exact: true }).click();
  await expect(sheet).toHaveCount(0);
  await expect(phone.getByRole("button", { name: /^Go European/ })).toBeVisible();
});

test("onboarding carries the chosen name and priority through Relay setup", async ({ page }) => {
  test.setTimeout(60_000);
  await page.goto("/#/screens/onboarding-name");
  const phone = page.locator(".device-viewport");
  await phone.getByText("Your name", { exact: true }).click();
  await phone.getByRole("textbox", { name: "Your name" }).fill("Rowan");
  await phone.getByRole("button", { name: "Continue", exact: true }).click();
  await phone.getByRole("button", { name: /^Keep in touch/ }).click();
  await phone.getByRole("button", { name: "Get credits", exact: true }).click();
  await phone.getByRole("button", { name: /500 credits/ }).click();
  await phone.getByRole("button", { name: /^Go European/ }).click();
  await expect(phone.getByText(/Good to properly meet you, Rowan/)).toBeVisible({
    timeout: 15_000,
  });
  await expect(phone.getByText("keep in touch", { exact: true })).toBeVisible({ timeout: 15_000 });
  await expect(
    page.locator(".device-picker").getByRole("button", { name: "Replay", exact: true }),
  ).toBeVisible();
  await phone.getByRole("button", { name: "Back", exact: true }).click();
  await expect(phone.getByRole("button", { name: /^Go European/ })).toBeVisible();
  await expect(
    page.locator(".device-picker").getByRole("radio", { name: "All three profiles", exact: true }),
  ).toBeVisible();
  await page.locator(".device-picker").getByRole("button", { name: "Replay", exact: true }).click();
  await expect(phone.getByText("Your name", { exact: true })).toBeVisible();
});

test("Connections opens Relay with an inline preference and separate credits", async ({ page }) => {
  await page.goto("/#/screens/connections");
  const phone = page.locator(".device-viewport");
  await phone.getByRole("button", { name: /^Eigin Relay/ }).click();
  await expect(page).toHaveURL(/screens\/eigin-provider$/);
  const preference = phone.getByRole("button", { name: /^AI preference/ });
  await expect(preference).toHaveAttribute("aria-expanded", "false");
  await preference.click();
  await phone.getByRole("radio", { name: "ChatGPT", exact: true }).click();
  await expect(phone.getByRole("radio", { name: "ChatGPT", exact: true })).toBeChecked();
  await preference.click();
  await expect(preference).toContainText("ChatGPT");
  await expect(phone.locator(".visual")).toHaveCount(0);
  await expect(phone.getByRole("dialog")).toHaveCount(0);
  await phone.getByRole("button", { name: "Get more credits" }).click();
  await phone.getByRole("button", { name: /500 credits/ }).click();
  await expect(preference).toContainText("ChatGPT");
  await phone.getByRole("button", { name: "Back", exact: true }).click();
  await expect(page).toHaveURL(/screens\/connections$/);
});

test("Relay information explains shared privacy, European hosting and credits", async ({
  page,
}) => {
  await page.goto("/#/screens/eigin-provider");
  const phone = page.locator(".device-viewport");
  await phone.getByRole("button", { name: "How it works" }).click();
  const sheet = phone.getByRole("dialog");
  for (const title of ["Always private", "Hosted in Europe", "What a credit is"]) {
    await expect(sheet.getByText(title, { exact: true })).toBeVisible();
  }
  await expect(
    sheet.getByText("Cloud providers don’t retain your chats or use them to train AI."),
  ).toBeVisible();
  await expect(sheet.getByText("Curated models", { exact: true })).toHaveCount(0);
  await expect(sheet.getByText(/by European-owned companies/)).toHaveCount(0);
});
