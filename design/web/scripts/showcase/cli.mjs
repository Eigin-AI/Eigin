// Renders the gallery's registered showcase shots to design/assets/showcase/.
// Usage: node --experimental-strip-types scripts/showcase/cli.mjs [--png] [shot-id…]   (from design/web; all shots when none named)
import { execFileSync } from "node:child_process";
import { shotEntries } from "../../src/gallery/showcase/entries.ts";

const args = process.argv.slice(2);
const format = args.includes("--png") ? "png" : "jpg";
const wanted = args.filter((arg) => arg !== "--png");

const ids = shotEntries.map((entry) => entry.id);
const unknown = wanted.filter((id) => !ids.includes(id));
if (unknown.length) {
  console.error(`Unknown shots: ${unknown.join(", ")}. Choose: ${ids.join(", ")}`);
  process.exit(1);
}
const selected = shotEntries.filter((entry) => !wanted.length || wanted.includes(entry.id));
execFileSync("just", ["generate", "gallery"], { stdio: "inherit" });
const { chromium } = await import("@playwright/test");
const { createServer } = await import("vite");
const { assetFile, displayPath, renderShot } = await import("./render.mjs");

// A private server on a free port, so a running gallery is left alone.
const server = await createServer({ server: { port: 0 }, logLevel: "error" });
await server.listen();
const browser = await chromium.launch();

try {
  const origin = server.resolvedUrls.local[0];
  const shots = await server.ssrLoadModule("/src/gallery/showcase/shots.ts");
  const { renderHash } = await server.ssrLoadModule("/src/gallery/showcase/shotUrl.ts");

  for (const entry of selected) {
    const size = shots.sizeOf(entry);
    const file = assetFile(shots.assetPath(entry, format));
    await renderShot({
      origin,
      hash: renderHash(entry.id, entry, entry),
      width: size.width,
      height: size.height,
      out: file,
      browser,
    });
    console.log(`${entry.id} -> ${displayPath(file)}`);
  }
} finally {
  await browser.close();
  await server.close();
}
