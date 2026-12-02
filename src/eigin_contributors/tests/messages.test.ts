import { testDatabaseUrl } from "./database.ts";
import { before, after, beforeEach, test } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { randomBytes } from "node:crypto";
import { Pool } from "pg";
import { Messages } from "../src/lib/server/messages.ts";
import type { SendResult } from "../src/lib/server/message-email.ts";
import { createPool } from "../src/lib/server/database.ts";
import {
  submit,
  digest,
  type Contract,
} from "../src/lib/server/submissions.ts";
import {
  Review,
  ReviewDenied,
  ReviewLimit,
  reviewerIds,
  isReviewer,
} from "../src/lib/server/review.ts";

const url = testDatabaseUrl();
const admin = createPool(url);
const schema = `review_test_${randomBytes(8).toString("hex")}`;
const pool = new Pool({
  connectionString: url,
  options: `-c search_path=${schema}`,
});
const author = {
  id: "1",
  gitlabId: "123",
  username: "author",
  name: "Author",
};
const reviewer = {
  id: "2",
  gitlabId: "999",
  username: "reviewer",
  name: "Reviewer",
};
let outcome: SendResult = {
  status: "accepted",
  providerId: "provider-id",
};
let sent: string[] = [];
const service = new Messages(
  pool,
  "999",
  "contribute@eigin.ai",
  async (_email, address) => {
    sent.push(address);
    return outcome;
  },
);
let contract: Contract;
const agreement = (version: string) => ({
  version,
  body: version,
  sha256: digest(version),
});
function form(expected = "", markdown = "# Private spec") {
  const data = new FormData();
  for (const [key, value] of Object.entries({
    email: "private@example.org",
    author: "Spec Author",
    authorEmail: "git@example.org",
    acceptedCla: "on",
    acceptedTerms: "on",
    expectedRevision: expected,
    claVersion: contract.cla.version,
    termsVersion: contract.terms.version,
    claHash: contract.cla.sha256,
    termsHash: contract.terms.sha256,
  }))
    data.set(key, value);
  data.set("file", new File([markdown], "spec.md"));
  return data;
}
async function submissionId() {
  return (
    await pool.query("SELECT id FROM submissions WHERE user_id=$1", [
      author.id,
    ])
  ).rows[0].id as string;
}

before(async () => {
  await admin.query(`CREATE SCHEMA ${schema}`);
  for (const name of [
    "001_auth.sql",
    "002_submissions.sql",
    "005_contract_history.sql",
    "011_call_messages.sql",
  ])
    await pool.query(
      await readFile(
        new URL(`../migrations/${name}`, import.meta.url),
        "utf8",
      ),
    );
});
beforeEach(async () => {
  sent = [];
  outcome = { status: "accepted", providerId: "provider-id" };
  await pool.query(
    "TRUNCATE call_messages, users, sessions, submissions, submission_revisions, call_contracts, call_contract_history, agreement_snapshots RESTART IDENTITY CASCADE",
  );
  await pool.query(
    "INSERT INTO users (gitlab_user_id,gitlab_username,display_name) VALUES (123,'author','Author'),(999,'reviewer','Reviewer')",
  );
  contract = {
    slug: "test-call",
    opensAt: new Date(Date.now() - 60000).toISOString(),
    closesAt: new Date(Date.now() + 60000).toISOString(),
    selectedAmountMinor: 50000,
    runnerUpAmountMinor: 25000,
    currency: "EUR",
    mode: "rehearsal",
    cla: agreement("cla-v1"),
    terms: agreement("terms-v1"),
  };
});
after(async () => {
  await pool.end();
  await admin.query(`DROP SCHEMA ${schema} CASCADE`);
  await admin.end();
});

async function draft() {
  await submit(pool, author, contract, form());
  return service.create(
    reviewer,
    contract.slug,
    "Call update",
    "Thank you. [Results](https://eigin.ai/results)",
    [],
  );
}
async function tested() {
  const id = await draft();
  await service.test(reviewer, contract.slug, id, "reviewer@example.org");
  return id;
}
test("reviewer permissions apply to every operation and call boundaries", async () => {
  const id = await draft();
  for (const user of [null, author]) {
    await assert.rejects(
      service.audience(user, contract.slug),
      ReviewDenied,
    );
    await assert.rejects(service.list(user, contract.slug), ReviewDenied);
    await assert.rejects(
      service.create(user, contract.slug, "x", "x", []),
      ReviewDenied,
    );
    await assert.rejects(
      service.test(user, contract.slug, id, "a@b.org"),
      ReviewDenied,
    );
    await assert.rejects(
      service.confirm(user, contract.slug, id, true),
      ReviewDenied,
    );
    await assert.rejects(
      service.next(user, contract.slug, id),
      ReviewDenied,
    );
  }
  await assert.rejects(
    service.test(reviewer, "another-call", id, "a@b.org"),
  );
  assert.equal(sent.length, 0);
});
test("test goes only to reviewer and confirmation requires test and acknowledgement", async () => {
  const id = await draft();
  await assert.rejects(service.confirm(reviewer, contract.slug, id, true));
  await service.test(reviewer, contract.slug, id, "reviewer@example.org");
  assert.deepEqual(sent, ["reviewer@example.org"]);
  await assert.rejects(
    service.confirm(reviewer, contract.slug, id, false),
  );
  const edited = await service.create(
    reviewer,
    contract.slug,
    "Edited",
    "Changed",
    [],
  );
  await assert.rejects(
    service.confirm(reviewer, contract.slug, edited, true),
  );
  await assert.rejects(
    service.test(reviewer, contract.slug, edited, "reviewer@example.org"),
    /Wait a minute/,
  );
});
test("confirmation and concurrent continuation do not duplicate accepted messages", async () => {
  const id = await tested();
  await Promise.all([
    service.confirm(reviewer, contract.slug, id, true),
    service.confirm(reviewer, contract.slug, id, true),
  ]);
  await Promise.all(
    Array.from({ length: 5 }, () =>
      service.next(reviewer, contract.slug, id),
    ),
  );
  await service.next(reviewer, contract.slug, id, true);
  assert.deepEqual(sent, ["reviewer@example.org", "private@example.org"]);
  assert.equal(
    (await service.list(reviewer, contract.slug)).deliveries.filter(
      (d) => !d.is_test,
    )[0].status,
    "accepted",
  );
});
test("uncertain outcomes are never retried, rejected requests can be retried", async () => {
  const id = await tested();
  await service.confirm(reviewer, contract.slug, id, true);
  outcome = { status: "rejected" };
  await service.next(reviewer, contract.slug, id);
  outcome = { status: "uncertain" };
  await service.next(reviewer, contract.slug, id, true);
  assert.equal(
    await service.next(reviewer, contract.slug, id, true),
    false,
  );
  assert.equal(await service.next(reviewer, contract.slug, id), false);
  assert.equal(sent.length, 3);
});
test("changed contacts invalidate confirmation; latest contacts and exclusions are respected", async () => {
  const id = await tested();
  const next = form(await submissionId());
  next.set("email", "NEW@example.org");
  await submit(pool, author, contract, next);
  assert.deepEqual(await service.audience(reviewer, contract.slug), [
    "new@example.org",
  ]);
  await assert.rejects(
    service.confirm(reviewer, contract.slug, id, true),
    /Contacts have changed/,
  );
  await assert.rejects(
    service.create(reviewer, contract.slug, "Update", "Thanks", [
      "new@example.org",
    ]),
  );
});
test("120 recipients resume in bounded requests and each gets one accepted message", async () => {
  await tested();
  // Use real submission rows to exercise the audience query and unique destinations.
  for (let i = 0; i < 119; i++) {
    const user = (
      await pool.query(
        "INSERT INTO users(gitlab_user_id,gitlab_username,display_name) VALUES($1,$2,'Author') RETURNING id",
        [1000 + i, `author${i}`],
      )
    ).rows[0];
    const person = { ...author, id: user.id, gitlabId: String(1000 + i) };
    const fields = form();
    fields.set("email", `person${i}@example.org`);
    await submit(pool, person, contract, fields);
  }
  const bulk = await service.create(
    reviewer,
    contract.slug,
    "Update",
    "Thanks",
    [],
  );
  await pool.query(
    "UPDATE call_message_deliveries SET updated_at=now()-interval '2 minutes' WHERE is_test",
  );
  await service.test(
    reviewer,
    contract.slug,
    bulk,
    "reviewer@example.org",
  );
  await service.confirm(reviewer, contract.slug, bulk, true);
  for (let i = 0; i < 120; i++)
    assert.equal(await service.next(reviewer, contract.slug, bulk), true);
  assert.equal(await service.next(reviewer, contract.slug, bulk), false);
  const deliveries = (
    await service.list(reviewer, contract.slug)
  ).deliveries.filter((d) => d.message_id === bulk && !d.is_test);
  assert.equal(deliveries.length, 120);
  assert.ok(deliveries.every((d) => d.status === "accepted"));
  assert.equal(
    new Set(sent.filter((a) => a !== "reviewer@example.org")).size,
    120,
  );
});

test("preparing a replacement or editing invalidates the old preview", async () => {
  const id = await tested();
  await service.create(
    reviewer,
    contract.slug,
    "Replacement",
    "New content",
    [],
  );
  await assert.rejects(service.confirm(reviewer, contract.slug, id, true));
  assert.equal(
    (await service.list(reviewer, contract.slug)).messages.length,
    1,
  );
});
test("abandoned claims stay uncertain and are not resent", async () => {
  const id = await tested();
  await service.confirm(reviewer, contract.slug, id, true);
  await pool.query(
    "UPDATE call_message_deliveries SET status='submitting',updated_at=now()-interval '3 minutes' WHERE NOT is_test",
  );
  assert.equal(await service.next(reviewer, contract.slug, id), false);
  assert.equal(
    await service.next(reviewer, contract.slug, id, true),
    false,
  );
  assert.equal(
    (await service.list(reviewer, contract.slug)).deliveries.find(
      (d) => !d.is_test,
    )?.status,
    "uncertain",
  );
});

test("shared case-variant contacts receive one copy across submissions", async () => {
  await draft();
  const duplicate = form();
  duplicate.set("email", "PRIVATE@example.org");
  await submit(pool, reviewer, contract, duplicate);
  assert.deepEqual(await service.audience(reviewer, contract.slug), [
    "private@example.org",
  ]);
  await assert.rejects(
    service.create(reviewer, contract.slug, "Update", "Thanks", [
      "private@example.org",
    ]),
  );
});

test("test throttling follows the acting reviewer rather than the draft creator", async () => {
  const id = await draft();
  const other = { ...reviewer, gitlabId: "998" };
  const sharing = new Messages(
    pool,
    "998,999",
    "contribute@eigin.ai",
    async () => ({ status: "accepted", providerId: "test-id" }),
  );
  await sharing.test(other, contract.slug, id, "reviewer@example.org");
  await assert.rejects(
    sharing.test(other, contract.slug, id, "reviewer@example.org"),
    /Wait a minute/,
  );
});

test("failure saving acceptance leaves the recipient claimed and never resends", async () => {
  const id = await tested();
  await service.confirm(reviewer, contract.slug, id, true);
  await pool.query(`CREATE FUNCTION reject_acceptance() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.status='accepted' AND NOT NEW.is_test THEN RAISE EXCEPTION 'simulated persistence failure'; END IF; RETURN NEW; END $$;
    CREATE TRIGGER reject_acceptance BEFORE UPDATE ON call_message_deliveries FOR EACH ROW EXECUTE FUNCTION reject_acceptance()`);
  try {
    await assert.rejects(service.next(reviewer, contract.slug, id));
    assert.equal(await service.next(reviewer, contract.slug, id), false);
    assert.equal(
      await service.next(reviewer, contract.slug, id, true),
      false,
    );
    assert.deepEqual(sent, [
      "reviewer@example.org",
      "private@example.org",
    ]);
  } finally {
    await pool.query(
      "DROP TRIGGER reject_acceptance ON call_message_deliveries; DROP FUNCTION reject_acceptance()",
    );
  }
});
