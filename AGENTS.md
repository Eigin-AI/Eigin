# Eigin monorepo project
Eigin is the application layer for personal AI: local-first native apps that turn any model into an agent that's truly yours.

## Project structure

- `src/` — all deployable Eigin apps
- `design/` — design tokens, prompts and assets
- `tools/` — Rust CLI for cross-cutting tasks
- `infra/` — infrastructure code
- `justfile` — project commands
- `docs/` — technical documentation
- `LICENSES/` — third-party license attributions

## Prerequisites

See the platform-specific AGENTS file for environment setup: 
- `src/eigin_ios/AGENTS.md`
- `src/eigin_relay/AGENTS.md`

## Build and test

```
just ci         # Run relevant MR checks locally, or use `just ci --plan` to preview them
just build      # Build all targets
just test       # Run standard suites; Postgres and website E2E are opt-in
just format     # Format all code
```

Run `just --list` for commands. See the [CLI guide](docs/src/contributing/build-from-source.md#command-guide) for targets, variants and defaults.

## GitLab

This project uses GitLab for issue tracking and merge requests:

- **Remote:** `dev/eigin` at `code.eigin.ai`
- **CLI:** Use `glab` to interact with issues and MRs from the command line
- **Common commands:**
  - `glab issue list` — list open issues
  - `glab issue view <number> --output json` — fetch issue details
  - `glab mr create` — create a merge request

When working on a task, issues typically provide the problem context and expected behavior. Merge requests should reference their originating issue.

## Documentation

- [`docs/src/introduction.md`](docs/src/introduction.md) — what Eigin is
- [`docs/src/system-context.md`](docs/src/system-context.md) — platform architecture
- [`docs/src/philosophy.md`](docs/src/philosophy.md) — design principles and constraints
- [Full docs index](docs/src/SUMMARY.md)

## Principles

**Formatting** — formatting is standardized and automated. Run `just format` before committing.

**Communication** — Write in plain, simple English. Keep prose short: short sentences, and lists over dense paragraphs. Make everything easy to parse at a glance.

**Comments** — document public APIs with summary comments. Use inline comments only for non-obvious logic. Explain what and why, not how. Write for the current state of the code, not what it isn't or how it was. Keep comments short and sharp always: non-summary comments should generally be a single line.

**Naming** — names should reflect behavior. A name describes what something does, not how it's built.

**Code structure** — prefer small files, a few hundred lines on average. If a file is growing long, split it up. Group related concepts together using folders and modules. Separate methods and top-level items with blank lines.

**Code Health** — when the CodeScene MCP is available, check changed, supported source files while coding. Aim for 10/10; the target range is 9.5–10. Compare existing files with their baseline and fix regressions introduced by the change. Keep unrelated cleanup out of scope. Follow the discovery checks in [the review guide](.pi/guidance/review-guide.md) before reporting CodeScene unavailable.

**Testing** — test behavior, not structure. Prefer outside-in tests with real dependencies. When dependencies are slow, unreliable, or unavailable, fake at the boundary. Don't test data models, fakes, or views.

**Optionality** — defer decisions until we have the information to make them well. When the shape of something isn't clear, implement the simplest thing: simple code is cheaper to change than a wrong abstraction. Abstract only when you're confident in the shape and expect the implementation to change underneath. The exception is sticky decisions (persisted schemas, protocol contracts) where optionality is structurally low — invest more care upfront.

**Legal text** — the contributor agreements (`docs/src/contributing/*-agreement.md`) are signed by version. Never reword or restyle them. Change them only on purpose, together with a new CLA version in `.gitlab/scripts/check-cla.sh`.
