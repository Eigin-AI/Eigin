import { expect, test } from "@playwright/test";

for (const state of ["Checking credits", "Claiming credits"]) {
  test(`${state} withholds credit actions and keeps local download usable`, async ({ page }) => {
    await page.goto("/#/screens/relay-onboarding");
    const phone = page.locator(".device-viewport");
    await page.locator(".device-picker").getByRole("radio", { name: state, exact: true }).click();
    await expect(phone.getByText(`${state}…`, { exact: true })).toHaveCount(1);
    await expect(phone.getByRole("status")).toHaveCount(0);
    await expect(phone.getByRole("button", { name: `${state}…`, exact: true })).toBeDisabled();
    for (const name of ["Claim credits", "Get credits", "Continue"]) {
      await expect(phone.getByRole("button", { name, exact: true })).toHaveCount(0);
    }
    await phone.getByRole("button", { name: "Download for later" }).click();
    await expect(phone.getByText(/Download a local model to use later/)).toBeVisible();
  });
}
