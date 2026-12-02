import { test } from "node:test";
import assert from "node:assert/strict";
import {
  renderEmail,
  validMailbox,
  scalewayMailer,
} from "../src/lib/server/message-email.ts";

test("email rendering strips raw HTML, images, and unsafe URLs", () => {
  const html = renderEmail(
    "Update",
    "# Thanks\n\n**Hello** [results](https://eigin.ai/results)\n\n<script>alert(1)</script>\n\n![tracking](https://bad.org/pixel)\n\n[bad](javascript:alert(1))",
  );
  assert.match(html, /<strong>Hello<\/strong>/);
  assert.match(html, /href="https:\/\/eigin.ai\/results"/);
  assert.doesNotMatch(html, /<script|<img|javascript:|bad.org/);
  assert.throws(() =>
    renderEmail("Header\r\nBcc: other@site.org", "Hello"),
  );
  assert.throws(() => renderEmail("", "Hello"));
  assert.equal(validMailbox("a@example.org\r\nBcc:x@y.org"), false);
});
test("Scaleway submits a single private recipient and preserves both bodies", async () => {
  const original = globalThis.fetch;
  try {
    globalThis.fetch = async (_url, init) => {
      const body = JSON.parse(String(init?.body));
      assert.deepEqual(body.to, [{ email: "recipient@example.org" }]);
      assert.equal(body.cc, undefined);
      assert.equal(body.bcc, undefined);
      assert.equal(body.text, "[Results](https://eigin.ai)");
      assert.equal(body.html, "<p>Results</p>");
      return Response.json({ emails: [{ id: "accepted-id" }] });
    };
    const send = scalewayMailer("project", "secret");
    const email = {
      subject: "Results",
      markdown: "[Results](https://eigin.ai)",
      html: "<p>Results</p>",
      sender: "contribute@eigin.ai",
    };
    assert.deepEqual(await send(email, "recipient@example.org"), {
      status: "accepted",
      providerId: "accepted-id",
    });
    globalThis.fetch = async () => {
      throw new Error("lost response");
    };
    assert.deepEqual(await send(email, "recipient@example.org"), {
      status: "uncertain",
    });
    globalThis.fetch = async () => new Response(null, { status: 500 });
    assert.deepEqual(await send(email, "recipient@example.org"), {
      status: "uncertain",
    });
    globalThis.fetch = async () => new Response(null, { status: 429 });
    assert.deepEqual(await send(email, "recipient@example.org"), {
      status: "rejected",
    });
  } finally {
    globalThis.fetch = original;
  }
});
