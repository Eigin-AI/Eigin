import { testDatabaseUrl } from "./database.ts";
import { test, expect } from "@playwright/test";
import { readFileSync } from "node:fs";
import { randomBytes } from "node:crypto";
import { createPool } from "../src/lib/server/database.ts";
import { digest } from "../src/lib/server/submissions.ts";

for (const javaScriptEnabled of [true]) {
  test.describe(
    javaScriptEnabled ? "hydrated" : "without JavaScript",
    () => {
      test.use({ javaScriptEnabled });
      test.skip(
        !process.env.EMAIL_TEST_LOG,
        "Use the configured email browser suite",
      );
      test("configured sending tests privately, pauses, and resumes without duplicate accepted emails", async ({
        page,
        context,
        browser,
      }, info) => {
        test.setTimeout(60_000);
        const pool = createPool(testDatabaseUrl());
        const marker = randomBytes(8).toString("hex");
        const slug = `messages-${marker}`;
        const base = `/review/calls/${slug}/messages`;
        const origin = "http://localhost:5276";
        const token = randomBytes(32).toString("base64url");
        const reviewerId =
          info.project.name === "desktop" ? 700000000003 : 700000000004;
        const ids: string[] = [];
        let sessionUser = "";
        const outsider = await browser.newContext({ baseURL: origin });
        try {
          sessionUser = (
            await pool.query(
              "INSERT INTO users(gitlab_user_id,gitlab_username,display_name) VALUES ($1,$2,'Selection reviewer') RETURNING id",
              [reviewerId, `messages-${marker}`],
            )
          ).rows[0].id;
          ids.push(sessionUser);
          await pool.query(
            "INSERT INTO sessions VALUES ($1,$2,clock_timestamp()+interval '1 hour')",
            [digest(token), sessionUser],
          );
          await context.addCookies([
            {
              name: "contributors_session",
              value: token,
              url: origin,
              httpOnly: true,
              sameSite: "Lax",
            },
          ]);
          const contract = {
            slug,
            opensAt: "2020-01-01T00:00:00Z",
            closesAt: "2020-02-01T00:00:00Z",
            selectedAmountMinor: 50000,
            runnerUpAmountMinor: 25000,
            currency: "EUR",
            mode: "rehearsal",
          };
          await pool.query(
            "INSERT INTO call_contracts VALUES ($1,$2,$3)",
            [
              slug,
              digest(JSON.stringify(contract)),
              JSON.stringify(contract),
            ],
          );
          await pool.query(
            "INSERT INTO agreement_snapshots VALUES ($1,'test',$2)",
            [digest(marker), marker],
          );
          for (let i = 0; i < 3; i++) {
            const id = (
              await pool.query(
                "INSERT INTO users(gitlab_user_id,gitlab_username,display_name) VALUES ($1,$2,$3) RETURNING id",
                [
                  8200000000000000 +
                    Math.floor(Math.random() * 1000000000000),
                  `selection-author-${marker}-${i}`,
                  `Author ${i}`,
                ],
              )
            ).rows[0].id;
            ids.push(id);
            const submission = (
              await pool.query(
                "INSERT INTO submissions(call_slug,user_id) VALUES ($1,$2) RETURNING id",
                [slug, id],
              )
            ).rows[0].id;
            const markdown = `# Proposal ${i}\n\nPrivate selection fixture.`;
            const revision = (
              await pool.query(
                `INSERT INTO submission_revisions
        (submission_id,markdown,filename,sha256,received_at,contact_email,author_name,author_email,cla_sha256,terms_sha256,consent)
        VALUES ($1,$2,'spec.md',$3,clock_timestamp(),$6,$4,'git@example.org',$5,$5,'{}') RETURNING id`,
                [
                  submission,
                  markdown,
                  digest(markdown),
                  `Author ${i}`,
                  digest(marker),
                  `${["a", "b", "c"][i]}-${marker}@example.org`,
                ],
              )
            ).rows[0].id;
            await pool.query(
              "UPDATE submissions SET current_revision_id=$1 WHERE id=$2",
              [revision, submission],
            );
          }
          expect((await outsider.request.get(base)).status()).toBe(404);
          await page.goto(base);
          await page.waitForLoadState("networkidle");
          await expect(
            page.getByRole("heading", {
              name: "Message contributors",
              exact: true,
            }),
          ).toBeVisible();
          await page
            .getByLabel("Subject", { exact: true })
            .fill("Call completed");
          await page
            .getByLabel("Message (Markdown)", { exact: true })
            .fill("Thank you. **Results** at https://eigin.ai");
          await page
            .getByRole("button", { name: "Prepare preview" })
            .click();
          await expect(
            page.getByRole("heading", { name: "Call completed" }),
          ).toBeVisible();
          const requests = () =>
            readFileSync(process.env.EMAIL_TEST_LOG!, "utf8")
              .split("\n")
              .filter(Boolean)
              .map((line) => JSON.parse(line))
              .filter((row) => row.to[0].email.includes(marker));
          const confirm = page.getByRole("button", {
            name: "Send to 3 contributors",
            exact: true,
          });
          await expect(confirm).toBeDisabled();
          await page
            .getByLabel("Your test email address")
            .fill(`test-${marker}@example.org`);
          await page
            .getByRole("button", { name: "Send test", exact: true })
            .click();
          await expect(page.getByRole("status")).toContainText(
            "Test accepted",
          );
          expect(requests().map((row) => row.to[0].email)).toEqual([
            `test-${marker}@example.org`,
          ]);
          await page
            .getByRole("checkbox", {
              name: "I checked the received test email and the recipient list.",
            })
            .check();
          await confirm.click();
          await expect
            .poll(() =>
              requests().some(
                (row) => row.to[0].email === `a-${marker}@example.org`,
              ),
            )
            .toBe(true);
          await page
            .getByRole("button", { name: "Pause after this email" })
            .click();
          await expect(
            page.getByText(
              "1 accepted by Scaleway · 2 remaining · 0 need attention",
            ),
          ).toBeVisible();
          await page.reload();
          await page
            .getByRole("button", { name: "Send remaining emails" })
            .click();
          await expect(
            page.getByText(
              "1 accepted by Scaleway · 1 remaining · 1 need attention",
            ),
          ).toBeVisible();
          await page.reload();
          await page
            .getByRole("button", { name: "Send remaining emails" })
            .click();
          await expect(
            page.getByText(
              "2 accepted by Scaleway · 0 remaining · 1 need attention",
            ),
          ).toBeVisible();
          await page
            .getByRole("button", { name: "Retry one rejected email" })
            .click();
          await expect(
            page.getByText(
              "3 accepted by Scaleway · 0 remaining · 0 need attention",
            ),
          ).toBeVisible();
          await page.reload();
          await expect(
            page.getByRole("button", { name: "Send remaining emails" }),
          ).toBeDisabled();
          const sent = requests();
          expect(
            sent.filter(
              (row) => row.to[0].email === `a-${marker}@example.org`,
            ),
          ).toHaveLength(1);
          expect(
            sent.filter(
              (row) => row.to[0].email === `b-${marker}@example.org`,
            ),
          ).toHaveLength(2);
          expect(
            sent.filter(
              (row) => row.to[0].email === `c-${marker}@example.org`,
            ),
          ).toHaveLength(1);
          expect(
            sent.every(
              (row) => row.to.length === 1 && !row.cc && !row.bcc,
            ),
          ).toBe(true);
          expect(new Set(sent.map((row) => row.html)).size).toBe(1);
        } finally {
          await pool.query(
            "DELETE FROM call_message_deliveries WHERE message_id IN (SELECT id FROM call_messages WHERE call_slug=$1)",
            [slug],
          );
          await pool.query(
            "DELETE FROM call_messages WHERE call_slug=$1",
            [slug],
          );
          await outsider.close().catch(() => {});
          await pool.query(
            "DELETE FROM selection_confirmations WHERE call_slug=$1",
            [slug],
          );
          await pool.query(
            "DELETE FROM selection_drafts WHERE call_slug=$1",
            [slug],
          );
          await pool.query(
            "DELETE FROM call_selections WHERE call_slug=$1",
            [slug],
          );
          await pool.query(
            "DELETE FROM sessions WHERE user_id=ANY($1::bigint[])",
            [ids],
          );
          await pool.query(
            "UPDATE submissions SET current_revision_id=NULL WHERE call_slug=$1",
            [slug],
          );
          await pool.query(
            "DELETE FROM submission_revisions WHERE submission_id IN (SELECT id FROM submissions WHERE call_slug=$1)",
            [slug],
          );
          await pool.query("DELETE FROM submissions WHERE call_slug=$1", [
            slug,
          ]);
          await pool.query("DELETE FROM call_contracts WHERE slug=$1", [
            slug,
          ]);
          await pool.query(
            "DELETE FROM agreement_snapshots WHERE sha256=$1",
            [digest(marker)],
          );
          await pool.query(
            "DELETE FROM users WHERE id=ANY($1::bigint[])",
            [ids],
          );
          await pool.end();
        }
      });
    },
  );
}
