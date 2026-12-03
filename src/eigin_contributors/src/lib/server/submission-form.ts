import type { Contract } from "./submissions.ts";

export class SubmissionFailure extends Error {
  status: number;
  constructor(message: string, status = 400) {
    super(message);
    this.status = status;
  }
}

export async function readSubmissionForm(form: FormData, contract: Contract) {
  const contact = readContact(form);
  validateAcceptance(form, contract);
  const expected = expectedRevision(form);
  const upload = await readUpload(form);
  return { ...contact, expected, upload };
}

function readContact(form: FormData) {
  const email = requiredText(form, "email", 254);
  const author = requiredText(form, "author", 200);
  const authorEmail = requiredText(form, "authorEmail", 254);
  if (![email, authorEmail].every((v) => /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(v)))
    throw new SubmissionFailure(
      "Enter valid contact and author email addresses.",
    );
  return { email, author, authorEmail };
}

function requiredText(form: FormData, name: string, limit: number) {
  const value = form.get(name);
  if (typeof value !== "string") throw new SubmissionFailure(`Check ${name}.`);
  const trimmed = value.trim();
  if (!trimmed || value.length > limit)
    throw new SubmissionFailure(`Check ${name}.`);
  if (/[\x00-\x1f\x7f]/.test(value))
    throw new SubmissionFailure(`Check ${name}.`);
  return trimmed;
}

function validateAcceptance(form: FormData, contract: Contract) {
  if (!["acceptedCla", "acceptedTerms"].every((k) => form.get(k) === "on"))
    throw new SubmissionFailure("Accept the CLA and participation terms.");
  const required = [
    ["claVersion", contract.cla.version],
    ["termsVersion", contract.terms.version],
    ["claHash", contract.cla.sha256],
    ["termsHash", contract.terms.sha256],
  ];
  if (required.some(([name, value]) => form.get(name) !== value))
    throw new SubmissionFailure(
      "The agreements changed. Reload and review the terms.",
      409,
    );
}

function expectedRevision(form: FormData) {
  const expected = form.get("expectedRevision");
  if (!expected) return null;
  if (typeof expected === "string" && /^\d+$/.test(expected)) return expected;
  throw new SubmissionFailure("Invalid revision.");
}

export type Upload = { markdown: string; filename: string };

async function readUpload(form: FormData): Promise<Upload | null> {
  const file = form.get("file");
  if (!(file instanceof File) || !file.name) return null;
  if (!validMarkdownFile(file))
    throw new SubmissionFailure(
      "Choose a Markdown (.md) file no larger than 256 KiB.",
    );
  const markdown = await decodeMarkdown(file);
  if (!markdown.trim() || markdown.includes("\0"))
    throw new SubmissionFailure(
      "Choose a nonempty Markdown file without null characters.",
    );
  return {
    markdown,
    filename: file.name.replace(/[\\/\x00-\x1f\x7f]/g, "_"),
  };
}

async function decodeMarkdown(file: File) {
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(
      await file.arrayBuffer(),
    );
  } catch {
    throw new SubmissionFailure("Choose a valid UTF-8 Markdown file.");
  }
}

function validMarkdownFile(file: File) {
  return (
    file.name.length <= 255 &&
    file.size <= 256 * 1024 &&
    file.name.toLowerCase().endsWith(".md")
  );
}
