import { expect, test } from "@playwright/test";

test("claim grants credits immediately; sharing is requested only before chat", async ({
  page,
}) => {
  await page.goto("/#/screens/relay-onboarding");
  const phone = page.locator(".device-viewport");
  await expect(phone.getByText("100 starter credits")).toBeVisible();
  await phone.getByRole("button", { name: "Claim credits", exact: true }).click();
  await expect(phone.getByRole("dialog")).toHaveCount(0);
  await expect(phone.getByText("100 starter credits ready")).toBeVisible();
  await expect(
    phone.getByText("You’re ready. Starter credits expire in 30 days. Tap for details."),
  ).toBeVisible();
  await phone.getByRole("button", { name: "Continue", exact: true }).click();
  await phone.getByRole("button", { name: "Not now", exact: true }).click();
  await expect(phone.getByText("100 starter credits ready")).toBeVisible();
  await phone.getByRole("button", { name: "Continue", exact: true }).click();
  await phone.getByRole("button", { name: "Allow", exact: true }).click();
  await expect(phone.getByRole("button", { name: /^Go European/ })).toHaveCount(0);
  await expect(phone.getByRole("button", { name: /^Claude/ })).toHaveCount(0);
  await expect(phone.getByRole("textbox")).toBeVisible();
});

for (const scenario of ["Offer unavailable"]) {
  test(`${scenario} offers purchases without a fresh grant`, async ({ page }) => {
    await page.goto("/#/screens/relay-onboarding");
    await page
      .locator(".device-picker")
      .getByRole("radio", { name: scenario, exact: true })
      .click();
    const phone = page.locator(".device-viewport");
    await expect(phone.getByRole("button", { name: "Claim credits", exact: true })).toHaveCount(0);
    await expect(phone.locator(".notice")).toHaveCount(0);
    await expect(phone.locator(".balance")).toHaveCount(0);
    await phone.getByRole("button", { name: "Get credits", exact: true }).click();
    await expect(phone.getByRole("heading", { name: "Share with Eigin?" })).toHaveCount(0);
    await phone.getByRole("button", { name: /500 credits/ }).click();
    await expect(phone.getByText("You have 500 credits")).toHaveCount(0);
    await phone.getByRole("button", { name: "Continue", exact: true }).click();
    await phone.getByRole("button", { name: "Allow", exact: true }).click();
    await expect(phone.getByRole("textbox")).toBeVisible();
  });
}

test("restoring an existing offer preserves remaining credits and expiry", async ({ page }) => {
  await page.goto("/#/screens/relay-onboarding");
  await page
    .locator(".device-picker")
    .getByRole("radio", { name: "Offer unavailable", exact: true })
    .click();
  const phone = page.locator(".device-viewport");
  await phone.getByRole("button", { name: "Get credits", exact: true }).click();
  await phone.getByRole("button", { name: "Restore credits", exact: true }).click();
  await expect(phone.getByText("120 starter credits ready")).toBeVisible();
  await expect(phone.getByText(/expire in 20 days/)).toBeVisible();
});

test("local download stays optional and returns to the offer", async ({ page }) => {
  await page.goto("/#/screens/relay-onboarding");
  const phone = page.locator(".device-viewport");
  await phone.getByRole("button", { name: "Download for later" }).click();
  await expect(phone.getByText(/Download a local model to use later/)).toBeVisible();
  await phone.getByRole("button", { name: "Download", exact: true }).click();
  await phone.getByRole("button", { name: "Back to setup", exact: true }).click();
  await expect(phone.getByRole("button", { name: "Claim credits", exact: true })).toBeVisible();
});

test("offer reassures about billing and discloses expiry in its details", async ({ page }) => {
  await page.goto("/#/screens/relay-onboarding");
  const phone = page.locator(".device-viewport");
  await expect(
    phone.getByText("Try free cloud AI. No subscription or automatic charge. Tap for details."),
  ).toBeVisible();
  await phone.getByRole("button", { name: /100 starter credits/ }).click();
  await expect(
    phone.getByRole("dialog").getByText("Starter credit expiry", { exact: true }),
  ).toBeVisible();
  await expect(
    phone.getByRole("dialog").getByText(/Starter credits expire 30 days after claiming/),
  ).toBeVisible();
});

test("purchased balance continues through consent without a promotional card", async ({ page }) => {
  await page.goto("/#/screens/relay-onboarding");
  await page
    .locator(".device-picker")
    .getByRole("radio", { name: "Purchased credits", exact: true })
    .click();
  const phone = page.locator(".device-viewport");
  await expect(phone.getByText("You have 500 credits")).toHaveCount(0);
  await expect(phone.getByRole("button", { name: /starter credits/ })).toHaveCount(0);
  await phone.getByRole("button", { name: "Continue", exact: true }).click();
  await phone.getByRole("button", { name: "Allow", exact: true }).click();
  await expect(phone.getByRole("textbox")).toBeVisible();
});
