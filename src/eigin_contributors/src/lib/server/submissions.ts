import { createHash } from "node:crypto";
import type { Pool, PoolClient } from "pg";
import type { User } from "./auth.ts";
import {
  readSubmissionForm,
  SubmissionFailure,
  type Upload,
} from "./submission-form.ts";
export { SubmissionFailure } from "./submission-form.ts";

export const digest = (text: string) =>
  createHash("sha256").update(text).digest("hex");
export type Agreement = { version: string; body: string; sha256: string };
export type Contract = {
  slug: string;
  opensAt: string;
  closesAt: string;
  selectedAmountMinor: number;
  runnerUpAmountMinor: number;
  currency: string;
  mode: "rehearsal" | "production";
  cla: Agreement;
  terms: Agreement;
};
export const consentStatements = (mode: Contract["mode"]) => ({
  cla:
    mode === "rehearsal"
      ? "I acknowledge the Individual CLA for this rehearsal only. This is not a signature."
      : "I sign the Eigin Individual CLA v1.0 for this submission.",
  terms:
    mode === "rehearsal"
      ? "I acknowledge the participation terms for this rehearsal only."
      : "I accept the participation terms.",
});

export type Revision = {
  id: string;
  markdown: string;
  filename: string;
  sha256: string;
  receivedAt: string;
  email: string;
  author: string;
  authorEmail: string;
  acceptance: {
    cla: { version: string; sha256: string; statement: string };
    terms: { version: string; sha256: string; statement: string };
    mode: string;
  };
};
const revision = (row: Record<string, any>): Revision => ({
  id: row.id,
  markdown: row.markdown,
  filename: row.filename,
  sha256: row.sha256,
  receivedAt: new Date(row.received_at).toISOString(),
  email: row.contact_email,
  author: row.author_name,
  authorEmail: row.author_email,
  acceptance: {
    cla: {
      version: row.cla_version,
      sha256: row.cla_sha256,
      statement: row.consent.cla,
    },
    terms: {
      version: row.terms_version,
      sha256: row.terms_sha256,
      statement: row.consent.terms,
    },
    mode: row.consent.mode,
  },
});

/** Own submissions only. No caller-selected owner or revision is exposed through HTTP. */
export async function current(
  pool: Pool,
  userId: string,
  slug: string,
): Promise<Revision | null> {
  const result = await pool.query(
    "SELECT r.*, c.version AS cla_version, t.version AS terms_version FROM submissions s JOIN submission_revisions r ON r.id = s.current_revision_id JOIN agreement_snapshots c ON c.sha256=r.cla_sha256 JOIN agreement_snapshots t ON t.sha256=r.terms_sha256 WHERE s.user_id = $1 AND s.call_slug = $2",
    [userId, slug],
  );
  return result.rows[0] ? revision(result.rows[0]) : null;
}

/** Prefill only acceptance of the exact current agreement and statement. */
export function acceptedAgreements(saved: Revision | null, contract: Contract) {
  const evidence = saved?.acceptance;
  const sameMode = evidence?.mode === contract.mode;
  const matches = (kind: "cla" | "terms") =>
    !!(
      sameMode &&
      evidence &&
      evidence[kind].version === contract[kind].version &&
      evidence[kind].sha256 === contract[kind].sha256 &&
      evidence[kind].statement === consentStatements(contract.mode)[kind]
    );
  return {
    cla: matches("cla"),
    terms: matches("terms"),
  };
}

/** Validate a bounded upload, then atomically replace the current private revision. */
export async function submit(
  pool: Pool,
  user: User,
  contract: Contract,
  form: FormData,
): Promise<Revision> {
  const { email, author, authorEmail, expected, upload } =
    await readSubmissionForm(form, contract);
  const client = await pool.connect();
  try {
    await client.query("BEGIN");
    const entry = await lockSubmission(client, contract, user.id, expected);
    await requireRevisionCapacity(client, entry.id);
    const content = await resolveContent(
      client,
      upload,
      entry.current_revision_id,
    );
    await storeAgreements(client, contract);
    const received = await checkSubmissionWindow(client, contract);
    const consent = {
      mode: contract.mode,
      gitlabId: user.gitlabId,
      username: user.username,
      ...consentStatements(contract.mode),
      claVersion: contract.cla.version,
      termsVersion: contract.terms.version,
      acceptedAt: received.toISOString(),
    };
    const result = await client.query(
      "INSERT INTO submission_revisions (submission_id,markdown,filename,sha256,received_at,contact_email,author_name,author_email,cla_sha256,terms_sha256,consent) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) RETURNING *",
      [
        entry.id,
        content.markdown,
        content.filename,
        digest(content.markdown),
        received,
        email,
        author,
        authorEmail,
        contract.cla.sha256,
        contract.terms.sha256,
        consent,
      ],
    );
    await client.query(
      "UPDATE submissions SET current_revision_id=$1 WHERE id=$2",
      [result.rows[0].id, entry.id],
    );
    await client.query("COMMIT");
    return revision({
      ...result.rows[0],
      cla_version: contract.cla.version,
      terms_version: contract.terms.version,
    });
  } catch (error) {
    await client.query("ROLLBACK");
    throw error;
  } finally {
    client.release();
  }
}

async function lockSubmission(
  client: PoolClient,
  contract: Contract,
  userId: string,
  expected: string | null,
) {
  const snapshot = JSON.stringify(contract);
  const hash = digest(snapshot);
  await client.query(
    "INSERT INTO call_contracts VALUES ($1,$2,$3) ON CONFLICT DO NOTHING",
    [contract.slug, hash, snapshot],
  );
  const locked = await client.query(
    "SELECT sha256 FROM call_contracts WHERE slug=$1 FOR UPDATE",
    [contract.slug],
  );
  if (locked.rows[0].sha256 !== hash)
    throw new SubmissionFailure(
      "Call conditions have changed. Contact the administrator before submitting.",
      409,
    );
  await client.query(
    "INSERT INTO submissions (call_slug,user_id) VALUES ($1,$2) ON CONFLICT DO NOTHING",
    [contract.slug, userId],
  );
  const entry = (
    await client.query(
      "SELECT * FROM submissions WHERE call_slug=$1 AND user_id=$2 FOR UPDATE",
      [contract.slug, userId],
    )
  ).rows[0];
  if (entry.current_revision_id !== expected)
    throw new SubmissionFailure(
      "A newer revision exists. Reload before replacing it.",
      409,
    );
  return entry;
}

async function requireRevisionCapacity(client: PoolClient, id: string) {
  const limit = 20;
  const {
    rows: [history],
  } = await client.query(
    "SELECT count(*)::int AS used FROM (SELECT 1 FROM submission_revisions WHERE submission_id=$1 LIMIT $2) recent",
    [id, limit],
  );
  if (history.used >= limit)
    throw new SubmissionFailure(
      `This call allows ${limit} saved versions. Your latest version is unchanged.`,
      409,
    );
}

async function resolveContent(
  client: PoolClient,
  upload: Upload | null,
  revisionId: string | null,
): Promise<Upload> {
  const content =
    upload ??
    (revisionId
      ? (
          await client.query(
            "SELECT markdown,filename FROM submission_revisions WHERE id=$1",
            [revisionId],
          )
        ).rows[0]
      : null);
  if (!content) throw new SubmissionFailure("Choose a Markdown file.");
  return content;
}

async function storeAgreements(client: PoolClient, contract: Contract) {
  for (const agreement of [contract.cla, contract.terms]) {
    if (digest(agreement.body) !== agreement.sha256)
      throw new Error("Agreement snapshot mismatch");
    await client.query(
      "INSERT INTO agreement_snapshots VALUES ($1,$2,$3) ON CONFLICT DO NOTHING",
      [agreement.sha256, agreement.version, agreement.body],
    );
  }
}

async function checkSubmissionWindow(
  client: PoolClient,
  contract: Contract,
): Promise<Date> {
  const received = (await client.query("SELECT clock_timestamp() AS now"))
    .rows[0].now;
  if (
    received < new Date(contract.opensAt) ||
    received >= new Date(contract.closesAt)
  )
    throw new SubmissionFailure(
      "Submissions are closed. Your previous revision is unchanged.",
      409,
    );
  return received;
}
