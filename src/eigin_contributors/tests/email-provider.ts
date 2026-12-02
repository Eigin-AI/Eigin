import { appendFileSync, readFileSync } from "node:fs";
import { testDatabaseUrl } from "./database.ts";

// This preload runs only in the isolated browser-test server.
testDatabaseUrl();
const log = process.env.EMAIL_TEST_LOG;
if (!log || process.env.TEM_SECRET_KEY !== "browser-test-only")
  throw new Error("Email test boundary requires isolated configuration");
const original = globalThis.fetch;
globalThis.fetch = async (input, init) => {
  const url = input instanceof Request ? input.url : String(input);
  if (!url.startsWith("https://api.scaleway.com/"))
    return original(input, init);
  if (!url.endsWith("/transactional-email/v1alpha1/regions/fr-par/emails"))
    throw new Error("Unexpected Scaleway request in test");
  const body = JSON.parse(String(init?.body));
  const address = body.to[0].email as string;
  const previous = readFileSync(log, "utf8")
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line));
  appendFileSync(log, JSON.stringify(body) + "\n");
  await new Promise((resolve) => setTimeout(resolve, 750));
  if (
    address.startsWith("b-") &&
    !previous.some((row) => row.to[0].email === address)
  )
    return Response.json({ message: "Rate limited" }, { status: 429 });
  return Response.json({ emails: [{ id: crypto.randomUUID() }] });
};
