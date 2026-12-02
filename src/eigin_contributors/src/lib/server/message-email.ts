import { marked, Renderer } from "marked";
import sanitizeHtml from "sanitize-html";

/** Validate a single mailbox without allowing header control characters. */
export function validMailbox(value: string) {
  return (
    value.length <= 254 &&
    /^[^\s@\x00-\x1f\x7f]+@[^\s@\x00-\x1f\x7f]+\.[^\s@\x00-\x1f\x7f]+$/.test(
      value,
    )
  );
}

/** Render the same conservative HTML for preview, test, and delivery. */
export function renderEmail(subject: string, markdown: string) {
  if (
    !subject.trim() ||
    subject.length > 200 ||
    /[\r\n\x00-\x1f\x7f]/.test(subject)
  )
    throw new Error(
      "Enter a subject of at most 200 characters without line breaks.",
    );
  if (!markdown.trim() || markdown.length > 20000)
    throw new Error("Enter a message of at most 20,000 characters.");
  const renderer = new Renderer();
  renderer.html = () => "";
  renderer.image = () => "";
  const body = sanitizeHtml(
    marked.parse(markdown, { renderer, async: false }),
    {
      allowedTags: [
        "p",
        "h1",
        "h2",
        "h3",
        "ul",
        "ol",
        "li",
        "strong",
        "em",
        "a",
        "blockquote",
        "br",
        "hr",
        "pre",
        "code",
      ],
      allowedAttributes: { a: ["href"] },
      allowedSchemes: ["https", "http", "mailto"],
      allowProtocolRelative: false,
    },
  );
  return `<html><body><main style="font-family:Arial,sans-serif;font-size:16px;line-height:1.6;max-width:640px;margin:24px auto;color:#222">${body}</main></body></html>`;
}

export type Email = {
  subject: string;
  markdown: string;
  html: string;
  sender: string;
};
export type SendResult = {
  status: "accepted" | "rejected" | "uncertain";
  providerId?: string;
};
export type Mailer = (
  email: Email,
  address: string,
) => Promise<SendResult>;

/** Submit one recipient; ambiguous responses must never be automatically retried. */
export function scalewayMailer(project: string, key: string): Mailer {
  return async (email, address) => {
    try {
      const response = await fetch(
        "https://api.scaleway.com/transactional-email/v1alpha1/regions/fr-par/emails",
        {
          method: "POST",
          headers: {
            "X-Auth-Token": key,
            "Content-Type": "application/json",
          },
          signal: AbortSignal.timeout(10000),
          body: JSON.stringify({
            project_id: project,
            from: { email: email.sender, name: "Eigin" },
            to: [{ email: address }],
            subject: email.subject,
            text: email.markdown,
            html: email.html,
            additional_headers: [{ key: "Reply-To", value: email.sender }],
          }),
        },
      );
      if (!response.ok)
        return {
          status: [400, 401, 403, 422, 429].includes(response.status)
            ? "rejected"
            : "uncertain",
        };
      const body = await response.json();
      const id = body.emails?.[0]?.id;
      return typeof id === "string"
        ? { status: "accepted", providerId: id }
        : { status: "uncertain" };
    } catch {
      return { status: "uncertain" };
    }
  };
}
