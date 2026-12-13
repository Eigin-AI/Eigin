import { expect, test } from "@playwright/test";

const guidance =
  "Eigin targets iPhone 15 or later for local models. You can still use Eigin with cloud AI.";

// These gallery checks keep the mirrored onboarding and Settings states reviewable.
test("unsupported onboarding explains local availability without offering a download", async ({
  page,
}) => {
  await page.goto("/#/screens/relay-onboarding");
  await page
    .locator(".device-picker")
    .getByRole("radio", { name: "unsupported device", exact: true })
    .click();
  const phone = page.locator(".device-viewport");
  await expect(phone.getByText(/Our first chat uses private cloud AI/)).toBeVisible();
  await phone.getByRole("button", { name: "Download for later" }).click();
  await expect(phone.getByText("This device isn’t supported.")).toBeVisible();
  await expect(phone.getByText(guidance)).toBeVisible();
  await expect(phone.getByRole("button", { name: "Download", exact: true })).toHaveCount(0);
  await expect(phone.getByRole("button", { name: "Retry", exact: true })).toHaveCount(0);
  await phone.getByRole("button", { name: "Back to setup", exact: true }).click();
  await expect(phone.getByRole("button", { name: "Claim credits", exact: true })).toBeVisible();
  await expect(phone.getByRole("button", { name: "Connect your own provider" })).toHaveCount(0);
});

test("local download leaves the explanation accessible and explains when switching is possible", async ({
  page,
}) => {
  await page.goto("/#/screens/relay-onboarding");
  const phone = page.locator(".device-viewport");
  await phone.getByRole("button", { name: "Download for later" }).click();
  await expect(phone.getByText("Chat locally without using credits.")).toBeVisible();
  await expect(phone.getByText(/Download a local model to use later/)).toBeVisible();
  await phone.getByRole("button", { name: "Download", exact: true }).click();
  await expect(phone.getByRole("button", { name: "Download", exact: true })).toHaveCount(0);
  await phone.getByRole("button", { name: "Back to setup", exact: true }).click();
  await phone.getByRole("button", { name: "Download for later" }).click();
  await expect(phone.getByRole("button", { name: "Back to setup", exact: true })).toBeVisible();
});

for (const stage of ["failed", "storage blocked"]) {
  test(`${stage} local downloads remain retryable on supported devices`, async ({ page }) => {
    await page.goto("/#/screens/relay-onboarding");
    await page.evaluate(() => document.fonts.ready);
    const phone = page.locator(".device-viewport");
    await phone.getByRole("button", { name: "Download for later" }).click();
    const state = page.locator(".device-picker").getByRole("radio", { name: stage, exact: true });
    await state.click();
    await expect(state).toBeChecked();
    if (stage === "storage blocked") {
      await expect(
        phone.getByText("There isn’t enough free storage to download the local model."),
      ).toBeVisible();
    }
    await phone.getByRole("button", { name: "Retry", exact: true }).click();
    await expect(phone.getByRole("button", { name: "Back to setup", exact: true })).toBeVisible();
  });
}

test("unsupported Settings keeps local requirements visible without a setup action", async ({
  page,
}) => {
  await page.goto("/#/screens/connections");
  await page
    .locator(".device-picker")
    .getByRole("radio", { name: "unsupported device", exact: true })
    .click();
  const phone = page.locator(".device-viewport");
  await expect(phone.getByText("Local model", { exact: true })).toBeVisible();
  await expect(phone.getByText(`This device isn’t supported. ${guidance}`)).toBeVisible();
  await expect(phone.getByRole("button", { name: /Local model/ })).toHaveCount(0);
  await page
    .locator(".device-picker")
    .getByRole("radio", { name: "supported device", exact: true })
    .click();
  await phone.getByRole("button", { name: /Local model/ }).click();
  await expect(page).toHaveURL(/screens\/local-model$/);
});
