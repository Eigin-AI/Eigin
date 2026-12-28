# Build from source

Install the toolchain for the source project you want to work on:

| Project | Development host | Toolchain |
|---|---|---|
| iOS app | macOS | Rust, Node/npm for SDK notices, Xcode 26 / iOS 26 SDK, XcodeGen, SwiftFormat |
| SDK | macOS or Linux | Rust 1.99.1; Node/npm for notices and browser bindings, Xcode for Apple bindings |
| CLI | macOS or Linux | Rust 1.99.1 |
| Relay and repository tools | Anywhere Rust runs | Rust; Docker for database tests |
| Website, web test host, design gallery, contributor portal | macOS or Linux | Rust, Node.js 22.17+, npm 10+ |

## Prerequisites

| Tool | Installation / setup |
|---|---|
| [Rustup](https://rustup.rs) | Required by repository commands; SDK and CLI toolchains are pinned |
| [just](https://github.com/casey/just#installation) | `cargo install just` |
| [Python 3.11+](https://www.python.org/downloads/) | Install as `python3` for `just ci` and `just ci --plan` |
| Docker | Local CI uses Docker only for Postgres. Compilation runs on the host. |
| [Xcode 26](https://developer.apple.com/xcode/) | Install iOS 26 SDK and iPhone 17 Pro simulator; run `xcode-select -s /Applications/Xcode.app/Contents/Developer` |
| [XcodeGen](https://github.com/yonaskolb/XcodeGen#installing) | `brew install xcodegen` |
| [SwiftFormat](https://github.com/nicklockwood/SwiftFormat#how-do-i-install-it) | `brew install swiftformat` |
| [Node.js](https://nodejs.org/) | With nvm: `nvm install 24 && nvm use 24` |
| Browser test engines | After web generation: `npx playwright install chromium firefox webkit`; add `--with-deps` on Linux |
| [mdBook](https://rust-lang.github.io/mdBook/guide/installation.html) | Install `mdbook-mermaid` too. Required for `just build docs`, `just run docs` and `just build all` |
| Terraform | Required for infrastructure work |

`just generate docs`, `just build docs`, `just run docs`, `just generate all` and `just build all` require the seven licensed fonts in `docs/fonts.json`. Place them under `design/assets/fonts/` using the [font setup instructions](../runbooks/docs-deployment.md#font-setup).

## Setup

Run from the repository root:

| Command | Purpose |
|---|---|
| `just hooks install` | Install git hooks once |
| `just config init` | Create `.env` |
| `just generate ios` | Prepare Apple SDK artifacts, iOS sources, and Xcode project |
| `just generate webapp` | Generate shared web assets and browser SDK artifacts |
| `just generate sdk web` | Prepare browser SDK artifacts only |
| `just generate` | Generate all targets; requires both Apple and web toolchains |
| `just config check` | Show configuration status |

Run `npm ci` at the repository root before iOS, web or SDK work and after changing the npm lockfile.
Relay-only work requires no generation. SDK setup details are in the [SDK guide](https://code.eigin.ai/dev/eigin/-/blob/main/src/eigin_sdk/README.md).

App configuration lives in `config/app.toml`; `.env` holds secrets. Features needing missing secrets stay inactive. Contributors can add their own inference provider key in the app without relay credentials.
Set `DEVELOPMENT_TEAM` in `.env` for physical-device builds; simulator builds do not need it.

## Command guide

Use `just <command> <target> [variant] [options]`. For example, `just build website` builds the marketing site, and `just test sdk web` tests browser bindings. `webapp` is the browser test host. Run `just --list` for commands.

`build`, `generate`, `test`, `lint` and `format` default to `all`. For merge requests, use `just ci --plan` to preview checks for your changes and `just ci` to run them.

| Command | What `all` includes |
|---|---|
| `just build` | iOS, relay, CLI, SDK (native and WASM), all npm workspaces (gallery/shared UI, website, webapp, contributor, browser SDK) and docs |
| `just generate` | Version files, iOS project and app inputs, webapp, website, gallery and contributor prerequisites, docs fonts and tokens, Apple and web SDK bindings, shared catalog and notices |
| `just test` | iOS, relay unit tests, CLI, SDK (Rust, Apple and web), gallery/shared UI, webapp, website standard checks and contributor app and content checks. Includes SDK web and webapp browser tests. |
| `just lint` and `just format` | iOS Swift, relay and CLI Rust, SDK Rust/Swift/web, webapp, website, contributor, gallery/shared UI (including ESLint), docs Markdown except signed agreements, and Rust tooling. Lint also validates iOS localization. |

Run `just clean --dry-run` to preview build outputs, then `just clean` for this checkout or `just clean weaver` for one target.

### Local CI

Worktrees share one CI slot and up to 25 GiB of cached builds per user. CI defaults to three build jobs and checks for 20 GiB free before starting a suite. `just ci --plan` skips the queue. `just test` and `just run` keep their own build outputs and can run independently.

See [local MR checks](https://code.eigin.ai/dev/eigin/-/blob/main/.buildkite/README.md#local-mr-checks) for native SDK prerequisites, limits, cancellation and cleanup.

### Build and test

Apple checks require macOS and Xcode. On Linux, select supported targets such as `just build relay`, `just test sdk rust` or `just test website`.

| Command | Scope |
|---|---|
| `just build sdk [native\|wasm]` | Build a runtime; defaults to both |
| `just generate sdk [apple\|web\|all]` | Generate host bindings; defaults to both |
| `just generate sdk notices [--check]` | Write or verify attribution without building bindings |
| `just test sdk [rust\|apple\|web]` | Run a single layer or all three by default |
| `just test ios EiginTests/SomeSuite` | Run one suite; append `/testName` for one test |

Run these separately from `all`:

- `just test relay postgres` and `just test contributor postgres` run database suites with Docker.
- `just test website e2e` runs browser tests. `just test website` runs checks and the static build.
- `just generate gallery showcase [ids...] [--png]` renders selected shots or all registered shots.
- `just generate ios screenshots` captures screenshots locally with the staging app. It needs no distribution credentials and uploads nothing.

See the [SDK test guide](https://code.eigin.ai/dev/eigin/-/blob/main/src/eigin_sdk/README.md#test-layers)
for focused commands and adding cases.

## Run

`run`, `logs` and `stop` require a target. Servers run in the background. The CLI runs in the foreground. Local iOS and relay commands default to staging. Use `--env production` to switch environments.

| Command | Target |
|---|---|
| `just run ios simulator --env staging` | iPhone 17 Pro simulator |
| `just run ios device [device]` | Paired iPhone; quote names containing spaces |
| `just run relay` | Local relay |
| `just run gallery` | Design gallery at localhost:5173 |
| `just run website` | Website at localhost:5174 |
| `just run webapp` | SDK browser test host at localhost:5175 |
| `just run contributor` | Contributor portal at localhost:5176 with local PostgreSQL (Docker) |
| `just run docs` | Generate docs assets and start mdBook |
| `just run cli init` | Headless SDK initialization |
| `just logs website --follow` | Stream logs; also works for `gallery`, `webapp`, `contributor` and `docs` |
| `just stop website` | Stop the server; use the same target as `run` |
| `just logs relay [since] [--follow]` | Relay logs |
| `just stop relay` | Stop relay |
| `just logs ios simulator [since] [--follow]` | Simulator logs |
| `just logs ios device [device] [since]` | Device logs |

`since` accepts durations such as `10m` or a date, and defaults to the last ten minutes.
Device runs need an unlocked, awake phone on the same network. The selected device is remembered; `EIGIN_DEVICE` overrides it for a session.
For web components and browser tests, see [Design system — Web](../design.md#web).

## Administration and publishing

Always name the action. Replace `<env>` with `staging` or `production`.

- `just config secret <name> --env <env>` reads a secret. `just config export relay --env <env>` and `just config export tf-vars --env <env>` print shell exports. `just config export ios` renders both environments.
- `just version show`, `just version check` and `just version sync` display, verify and update version files.
- `just infra bootstrap` is environment-independent. Every other action requires `--env`, including `just infra init --env staging` and `just infra plan --env staging`.
- `just grant keygen` prepares local keys. Choose one signing source: `just grant sign --local` or `just grant sign --env <env>`.
- `just release ios <action> --env <env>` requires `testflight`, `metadata`, `iap` or `screenshots`. The last action uploads existing captures. See [iOS releases](../ios/releasing.md).
- `just release website --env production` publishes the [website](../runbooks/website-deployment.md). Only production is supported.
