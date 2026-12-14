# Design system

The `design/` folder is the single source of truth for content generated into the Eigin apps. Edit a source, run `just generate`, and it flows into platform-native code.

| Folder | Generates |
|---|---|
| `tokens.json` | Design tokens: colour, type, spacing, layout, radius, strokes |
| `assets/` | Fonts, icons, app icon |
| `prompts/` | Agent prompt templates and skill flows |
| `knowledge/` | Bundled read-only knowledge about Eigin |
| `web/` | Svelte component library and gallery (see [Web](#web)) |

## Design tokens

`design/tokens.json`, in the [W3C Design Tokens format](https://design-tokens.github.io/community-group/format/), in two layers:

- **Palette**: raw colour primitives, referenced by the semantic layer.
- **Semantic tokens**: named by purpose, most with light and dark values. Cover colour, typography, spacing, layout, radius, and strokes. Layout tokens vary per breakpoint (mobile, tablet, desktop).

## Assets

`design/assets/` holds icons and fonts copied into platform resources during generation. Add licensed fonts locally; iOS and watchOS use system fonts when absent.

## Prompts

`design/prompts/` holds agent prompt text as Jinja templates, mirrored by folder into typed accessors: `prompts/skills/planning/instruction.jinja` becomes `Prompt.Skills.Planning.instruction`. A skill folder can also carry a `flows.toml` describing its flows (see [Skills](./agents/skills.md#flows)), compiled into a generated flow registry.

## Knowledge

`design/knowledge/` is the read-only knowledge that ships with the app: the Firm schema (`schemas.firm`) plus one seed entity per file about Eigin. It's a real [Firm](https://github.com/42futures/firm) workspace, so entries can be authored and validated with Firm tooling. See [Knowledge](./agents/knowledge.md#bundled-knowledge).

## Code generation

`just generate` defaults to `all`. Select a product with `just generate ios`, `just generate gallery` or `just generate website`, for example. It reads everything under `design/` and writes typed accessors into the selected apps' generated sources, so tokens, prompts, and knowledge are used through the type system rather than by raw string or path. Generated files are git-ignored, so machine-local font choices stay out of source control.

For the web, generation emits CSS custom properties (`tokens.css`, `typography.css`), the font files, and typed companions: `tokens.ts` (token values for styles that need them in TypeScript) and `icons.ts` (every icon as an SVG string).

## Design components

Eigin apps build a component library on the tokens. Components consume generated tokens directly, so a token change flows straight through without manual edits.

## Web

The root npm workspace contains two consumers of the generated web assets:

| Workspace | Purpose |
|---|---|
| `design/web/` (`@eigin/ui`) | Svelte 5 + TypeScript component library and gallery |
| `src/eigin_website/` (`@eigin/website`) | Static English/Danish marketing website using `@eigin/ui` |

Use Node.js **22.17 or newer** and npm **10 or newer**. Run installation from the repository root; both workspaces share `package-lock.json`.

```sh
npm ci
just generate gallery       # shared tokens, fonts, icons and typography
just generate website       # website prerequisites
just run gallery            # localhost:5173
just run website            # localhost:5174
just build gallery
just build website
just test gallery           # checks, build and class-reference check
just test website           # checks and static build
```

The servers have separate lifecycles: `just stop website`, `just stop gallery`, `just logs website`, and `just logs gallery`. Logs are written under `logs/`.

### Browser tests

Install the browser engines once, then run the suites from the repository root:

```sh
npx playwright install chromium webkit   # add --with-deps on Linux
just test website e2e                    # website browser tests
npm run test:e2e --workspace @eigin/ui    # gallery browser tests
```

The website prerenders the homepage, Roadmap, Trust, Contact, Support, Privacy,
and Terms under both `/en/` and `/da/` into `src/eigin_website/build/`. Privacy and
Terms retain their published English text in both locale shells. It uses static hosting, with an independent deployment lifecycle. See [website guidance](https://code.eigin.ai/dev/eigin/-/blob/main/src/eigin_website/AGENTS.md) for local preview, content editing, and build output. New dependency licenses are recorded in [the web inventory](https://code.eigin.ai/dev/eigin/-/blob/main/LICENSES/web-packages.md).

### Gallery

Browse components and screens in the sidebar. Screens are sketches of layout intent, not pixel traces — each holds exactly the content the real app has, in a device frame with real chrome. To add one: create it in `design/web/src/gallery/screens/`, register it in that folder's `index.ts`, and open it from the Screens list.

### Showcase

The Showcase section composes marketing shots: a gallery screen on a device, over a brand background, with a headline. Compose at `#/showcase/<id>` — screen, layout, background, size, scheme and tilt. The URL carries every change, so a link reproduces the shot.

Export with the Export JPEG or PNG buttons while the gallery runs, or headlessly:

  ```
  just generate gallery showcase          # every registered shot
  just generate gallery showcase hero     # selected shot IDs
  just generate gallery showcase --png    # PNG instead of JPEG
  ```

  Shots render at 2× to `design/assets/showcase/<platform>/<id>.jpg`. Commit the JPEGs — they are the assets we present. PNGs are for one-off use and stay out of the repo.

  The README and the docs introduction show a 1920-wide copy of the export:

  ```
  sips -Z 1920 -s format jpeg -s formatOptions 82 \
    design/assets/showcase/ios/get-eigin.jpg --out docs/src/images/get-eigin.jpg
  ```

- **Hero** puts any gallery screen on the phone. **Chat builder** puts a conversation you write there instead.
- **Keep** a shot by adding it to `design/web/src/gallery/showcase/entries.ts`. **Add a layout** as a component in `showcase/layouts/`.
- Render mode (`?render&t=<seconds>`) draws one shot alone and holds every animation at time `t` — step `t` for the frames of a video later.

Screen copy must stay fictional, as the [App Store rules](./compliance/app-store.md) require.

`design/assets/showcase/readme/` holds the README banner and deck renderers, which write to `docs/src/images/`.

## Docs theme

`just build docs` and `just run docs` generate `docs/theme/tokens.css` from
`design/tokens.json` using the same CSS renderer as the web hosts. The generator
also bundles verified fonts from `design/assets/fonts/` into the docs assets.
CI obtains these files from GitLab Secure Files before running the same generator.
Generated CSS and font binaries are ignored by Git.
See [Docs releases](./runbooks/docs-deployment.md) for font setup.

`docs/theme/custom.css` maps shared color, spacing, radius, letter-spacing, and
font-family tokens onto mdBook. Heading sizes and prose line spacing remain
docs-specific. The docs follow the system appearance unless the browser has a
saved mdBook theme. Light uses the website’s paper background. Coal selects the
shared dark colors.

Use mdBook 0.5.3 and mdbook-mermaid 0.17.0 to match CI, including the current-page
sidebar outline. For a direct mdBook invocation, first run `just generate docs`.
