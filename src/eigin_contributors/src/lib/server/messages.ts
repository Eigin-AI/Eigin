import { randomUUID } from "node:crypto";
import type { Pool, PoolClient } from "pg";
import type { User } from "./auth.ts";
import { isReviewer, ReviewDenied } from "./review.ts";
import { renderEmail, validMailbox, type Mailer } from "./message-email.ts";

export type Message = {
  id: string;
  call_slug: string;
  subject: string;
  markdown: string;
  html: string;
  sender: string;
  audience: string[];
  source_audience: string[];
  tested: boolean;
  confirmed: boolean;
  superseded: boolean;
};
/** Call-scoped messages with persisted acceptance tracking. */
export class Messages {
  private pool: Pool;
  private reviewers: string | undefined;
  private sender: string;
  private mailer?: Mailer;
  constructor(
    pool: Pool,
    reviewers: string | undefined,
    sender: string,
    mailer?: Mailer,
  ) {
    this.pool = pool;
    this.reviewers = reviewers;
    this.sender = sender;
    this.mailer = mailer;
  }
  private authorize(user: User | null) {
    if (!isReviewer(user, this.reviewers)) throw new ReviewDenied("Not found");
  }
  get configured() {
    return !!this.mailer && validMailbox(this.sender);
  }
  /** Read only the current private contact address for each submission. */
  async audience(user: User | null, slug: string): Promise<string[]> {
    this.authorize(user);
    const result = await this.pool.query(
      `SELECT DISTINCT lower(trim(r.contact_email)) AS address FROM submissions s JOIN submission_revisions r ON r.id=s.current_revision_id WHERE s.call_slug=$1 ORDER BY address`,
      [slug],
    );
    return result.rows.map((row) => row.address);
  }
  /** Read recent messages and their private delivery outcomes. */
  async list(user: User | null, slug: string) {
    this.authorize(user);
    const messages = await this.pool.query<Message>(
      "SELECT * FROM call_messages WHERE call_slug=$1 AND NOT superseded ORDER BY created_at DESC",
      [slug],
    );
    const deliveries = await this.pool.query<{
      message_id: string;
      address: string;
      is_test: boolean;
      status: string;
    }>(
      `SELECT d.message_id,d.address,d.is_test,CASE WHEN d.status='submitting' AND d.updated_at < now()-interval '2 minutes' THEN 'uncertain' ELSE d.status END AS status FROM call_message_deliveries d JOIN call_messages m ON m.id=d.message_id WHERE m.call_slug=$1 ORDER BY d.address`,
      [slug],
    );
    return { messages: messages.rows, deliveries: deliveries.rows };
  }
  private async get(slug: string, id: string) {
    const result = await this.pool.query<Message>(
      "SELECT * FROM call_messages WHERE id=$1 AND call_slug=$2",
      [id, slug],
    );
    if (!result.rows[0]) throw new Error("Message not found.");
    return result.rows[0];
  }
  /** Save a new immutable preview; changing content creates a new test requirement. */
  async create(
    user: User | null,
    slug: string,
    subject: string,
    markdown: string,
    excluded: string[],
  ) {
    this.authorize(user);
    const html = renderEmail(subject, markdown);
    const source = await this.audience(user, slug);
    const audience = source.filter((address) => !excluded.includes(address));
    if (!audience.length || audience.some((address) => !validMailbox(address)))
      throw new Error(
        "Select at least one recipient with a valid email address.",
      );
    const id = randomUUID();
    const client = await this.pool.connect();
    try {
      await client.query("BEGIN");
      await client.query("SELECT pg_advisory_xact_lock(hashtext($1))", [
        `message-call:${slug}`,
      ]);
      await client.query(
        "UPDATE call_messages SET superseded=true WHERE call_slug=$1 AND NOT confirmed",
        [slug],
      );
      await client.query(
        `INSERT INTO call_messages(id,call_slug,subject,markdown,html,sender,audience,creator,source_audience) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)`,
        [
          id,
          slug,
          subject.trim(),
          markdown,
          html,
          this.sender,
          JSON.stringify(audience),
          user!.gitlabId,
          JSON.stringify(source),
        ],
      );
      await client.query("COMMIT");
    } catch (e) {
      await client.query("ROLLBACK");
      throw e;
    } finally {
      client.release();
    }
    return id;
  }
  /** Invalidate an existing preview before editing its content. */
  async edit(user: User | null, slug: string, id: string) {
    this.authorize(user);
    await this.pool.query(
      "UPDATE call_messages SET superseded=true,tested=false WHERE id=$1 AND call_slug=$2 AND NOT confirmed",
      [id, slug],
    );
  }
  /** Send a test only to the reviewer-entered destination. */
  async test(user: User | null, slug: string, id: string, address: string) {
    this.authorize(user);
    if (!this.configured) throw new Error("Email sending is not configured.");
    if (!validMailbox(address))
      throw new Error("Enter a valid test email address.");
    const message = await this.get(slug, id);
    if (message.confirmed || message.superseded)
      throw new Error("This message is already confirmed.");
    const delivery = randomUUID();
    const client = await this.pool.connect();
    try {
      await client.query("BEGIN");
      await client.query("SELECT pg_advisory_xact_lock(hashtext($1))", [
        `message-test:${user!.gitlabId}`,
      ]);
      const recent = await client.query(
        `SELECT 1 FROM call_message_deliveries d JOIN call_messages m ON m.id=d.message_id WHERE d.test_actor=$1 AND d.is_test AND d.updated_at > now()-interval '1 minute' LIMIT 1`,
        [user!.gitlabId],
      );
      if (recent.rowCount)
        throw new Error("Wait a minute before sending another test.");
      await client.query(
        "INSERT INTO call_message_deliveries(id,message_id,address,is_test,status,test_actor) VALUES($1,$2,$3,true,'submitting',$4)",
        [delivery, id, address, user!.gitlabId],
      );
      await client.query("COMMIT");
    } catch (e) {
      await client.query("ROLLBACK");
      throw e;
    } finally {
      client.release();
    }
    const result = await this.submit(message, delivery, address);
    if (result === "accepted")
      await this.pool.query(
        "UPDATE call_messages SET tested=true WHERE id=$1",
        [id],
      );
    else
      throw new Error(
        result === "uncertain"
          ? "Test outcome is uncertain. Check your inbox and Scaleway."
          : "Scaleway rejected the test. Check email configuration.",
      );
  }
  /** Freeze the reviewed audience once, only after an accepted test and acknowledgement. */
  async confirm(
    user: User | null,
    slug: string,
    id: string,
    acknowledged: boolean,
  ) {
    this.authorize(user);
    if (!this.configured || !acknowledged)
      throw new Error(
        "Check the test email and acknowledge it before sending.",
      );
    const client = await this.pool.connect();
    try {
      await client.query("BEGIN");
      await client.query("SELECT pg_advisory_xact_lock(hashtext($1))", [
        `message-call:${slug}`,
      ]);
      const message = await this.lockTestedMessage(client, slug, id);
      if (!message.confirmed) await this.freezeAudience(client, message);
      await client.query("COMMIT");
    } catch (e) {
      await client.query("ROLLBACK");
      throw e;
    } finally {
      client.release();
    }
  }
  private async lockTestedMessage(
    client: PoolClient,
    slug: string,
    id: string,
  ): Promise<Message> {
    const row = await client.query<Message>(
      "SELECT * FROM call_messages WHERE id=$1 AND call_slug=$2 FOR UPDATE",
      [id, slug],
    );
    const message = row.rows[0];
    if (!message?.tested || message.superseded)
      throw new Error("Send a successful test first.");
    return message;
  }
  private async freezeAudience(client: PoolClient, message: Message) {
    await client.query(
      "LOCK TABLE submissions, submission_revisions IN SHARE MODE",
    );
    const contacts = await client.query(
      `SELECT DISTINCT lower(trim(r.contact_email)) AS address FROM submissions s JOIN submission_revisions r ON r.id=s.current_revision_id WHERE s.call_slug=$1 ORDER BY address`,
      [message.call_slug],
    );
    const current = contacts.rows.map((row) => row.address);
    if (JSON.stringify(message.source_audience) !== JSON.stringify(current))
      throw new Error(
        "Contacts have changed. Prepare and review a new message.",
      );
    for (const address of message.audience)
      await client.query(
        "INSERT INTO call_message_deliveries(id,message_id,address) VALUES($1,$2,$3)",
        [randomUUID(), message.id, address],
      );
    await client.query("UPDATE call_messages SET confirmed=true WHERE id=$1", [
      message.id,
    ]);
  }
  private async submit(message: Message, id: string, address: string) {
    let result;
    try {
      result = await this.mailer!(message, address);
    } catch {
      result = { status: "uncertain" as const };
    }
    await this.pool.query(
      "UPDATE call_message_deliveries SET status=$2,provider_id=$3,updated_at=now() WHERE id=$1",
      [id, result.status, result.providerId ?? null],
    );
    return result.status;
  }
  /** Claim and submit one recipient per request, keeping requests bounded. */
  async next(user: User | null, slug: string, id: string, retry = false) {
    this.authorize(user);
    if (!this.configured) throw new Error("Email sending is not configured.");
    const message = await this.get(slug, id);
    if (!message.confirmed) throw new Error("Confirm this message first.");
    const result = await this.pool.query(
      `UPDATE call_message_deliveries SET status='submitting',updated_at=now() WHERE id=(SELECT id FROM call_message_deliveries WHERE message_id=$1 AND NOT is_test AND status=$2 ORDER BY address LIMIT 1 FOR UPDATE SKIP LOCKED) RETURNING id,address`,
      [id, retry ? "rejected" : "pending"],
    );
    if (!result.rows[0]) return false;
    const status = await this.submit(
      message,
      result.rows[0].id,
      result.rows[0].address,
    );
    return status === "accepted";
  }
}
