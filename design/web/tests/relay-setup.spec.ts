import { expect, test } from "@playwright/test";

for (const outcome of ["cancelled", "pending", "failed"]) {
  test(`${outcome} purchase stays recoverable`, async ({ page }) => {
    await page.goto("/#/screens/relay-onboarding");
    await page
      .locator(".device-picker")
      .getByRole("radio", { name: "Offer unavailable", exact: true })
      .click();
    await page.locator(".device-picker").getByRole("radio", { name: outcome, exact: true }).click();
    const phone = page.locator(".device-viewport");
    await phone.getByRole("button", { name: "Get credits", exact: true }).click();
    await phone.getByRole("button", { name: /500 credits/ }).click();
    await expect(phone.getByRole("button", { name: /^Go European/ })).toHaveCount(0);
    await expect(phone.getByRole("dialog")).toBeVisible();
    await phone.getByRole("button", { name: "Restore credits" }).click();
    await phone.getByRole("button", { name: "Continue", exact: true }).click();
    await phone.getByRole("button", { name: "Allow", exact: true }).click();
    await expect(phone.getByRole("textbox")).toBeVisible();
  });
}

test("profile changes apply immediately without changing credits", async ({ page }) => {
  await page.goto("/#/screens/eigin-provider");
  const phone = page.locator(".device-viewport");
  await phone.getByRole("button", { name: /^AI preference/ }).click();
  await phone.getByRole("radio", { name: "Claude", exact: true }).click();
  await expect(phone.getByRole("button", { name: /^AI preference/ })).toContainText("Claude");
  await expect(phone.getByText("480", { exact: true })).toBeVisible();
});

test("onboarding carries the chosen name and priority through Relay setup", async ({ page }) => {
  test.setTimeout(60_000);
  await page.goto("/#/screens/onboarding-name");
  const phone = page.locator(".device-viewport");
  await phone.getByText("Your name", { exact: true }).click();
  await phone.getByRole("textbox", { name: "Your name" }).fill("Rowan");
  await phone.getByRole("button", { name: "Continue", exact: true }).click();
  await phone.getByRole("button", { name: /^Get stuff done/ }).click();
  await phone.getByRole("button", { name: "Claim credits", exact: true }).click();
  await phone.getByRole("button", { name: "Continue", exact: true }).click();
  await phone.getByRole("button", { name: "Allow", exact: true }).click();
  await expect(phone.getByText(/Good to properly meet you, Rowan/)).toBeVisible({
    timeout: 15_000,
  });
  await expect(phone.getByText("get stuff done", { exact: true })).toBeVisible({ timeout: 15_000 });
  await expect(
    page.locator(".device-picker").getByRole("button", { name: "Replay", exact: true }),
  ).toBeVisible();
  await phone.getByRole("button", { name: "Back", exact: true }).click();
  await expect(phone.getByText("100 starter credits ready")).toBeVisible();
  await phone.getByRole("button", { name: "Continue", exact: true }).click();
  await expect(phone.getByRole("dialog")).toHaveCount(0);
  await expect(phone.getByRole("textbox")).toBeVisible();
  await phone.getByRole("button", { name: "Back", exact: true }).click();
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

for (const [scenario, starterBalance, purchasedBalance] of [
  ["starter only", "196", "0"],
  ["starter and purchased", "120", "500"],
]) {
  test(`${scenario} shows matching balance rows with starter credits first`, async ({ page }) => {
    await page.goto("/#/screens/eigin-provider");
    await page.getByRole("radio", { name: scenario, exact: true }).click();
    const phone = page.locator(".device-viewport");
    const starter = phone
      .locator(".eigin-row")
      .filter({ has: page.getByText("Starter credits", { exact: true }) });
    const purchased = phone
      .locator(".eigin-row")
      .filter({ has: page.getByText("Purchased credits", { exact: true }) });
    await expect(starter.locator(".value")).toHaveText(starterBalance);
    await expect(purchased.locator(".value")).toHaveText(purchasedBalance);
    await expect(starter.locator(".description")).toHaveCount(0);
    const starterValue = await starter.locator(".value").boundingBox();
    const purchasedValue = await purchased.locator(".value").boundingBox();
    expect(starterValue!.y).toBeLessThan(purchasedValue!.y);
    expect(
      Math.abs(starterValue!.x + starterValue!.width - purchasedValue!.x - purchasedValue!.width),
    ).toBeLessThan(1);
    await expect(phone.getByRole("button", { name: /^AI preference/ })).toBeEnabled();

    for (const withoutStarter of ["in credit", "empty"]) {
      await page.getByRole("radio", { name: withoutStarter, exact: true }).click();
      await expect(starter).toHaveCount(0);
      await expect(purchased).toBeVisible();
    }
  });
}
