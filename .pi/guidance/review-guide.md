# Review guide

The things we ask for on nearly every MR. A reviewer reads this against the
diff so they get said once here instead of every time in review.

Grown by hand: when you catch yourself repeating a comment on an MR, add a
line. Keep each item one line and checkable.

## How to review

- Judge the diff against the plan and the issue. Don't review code the branch didn't touch.
- Severity: **must** (breaks or violates a rule below), **should**, **consider**. Lead with must.
- Cite `file:line` and quote the offending text. A finding you can't point at isn't one.
- Cap at ~10 findings. A few sharp and relevant comments beats a long list.
- At final review, use CodeScene if available. Report final Code Health scores for changed, supported source files and compare existing files with the MR base. Flag regressions and identify scores below the target in `AGENTS.md`; distinguish pre-existing findings from new ones.
- If tool discovery finds no CodeScene tools, run `pi mcp list` and check the configured server command (`cs-mcp`); an empty session tool list or missing `cs`/`codescene` executable does not establish unavailability.
- If CodeScene connects outside the session, use its configured MCP connection (stdio for `cs-mcp`) to run the analysis; report any connection or authentication failure precisely.
- Mark CodeScene unavailable only after checking both session discovery and configured servers; distinguish unsupported files from tooling failures, and preserve the score report with the baseline reference.
- No findings is a valid result. Say that and stop - LGTM.
- Skip formatting issues. Skip praise and change summaries.

## Comments and prose

### Comments, docs, and prompts should describe the current state.
Flag migration history, issue references, and comparisons with previous behaviour that aren't needed to understand or operate the current system.

### Comments should be one line, unless they're a doc summary.
`///` summaries stay short too.

### Comments shouldn't restate what the name already says.
If the name carries it, the comment can be deleted.

### Comments shouldn't say the same thing many times.
Across a comment and its code, or across two files.

### Comments, docs, and prompts should briefly explain purpose and action.
Flag implementation walkthroughs, repeated detail, and background the reader doesn't need to understand or use the thing.

### Comments and docs should say what a thing is, not what it isn't.
Flag "not X, but Y" framing and negative definitions.

## Design

### Check UI values against the design tokens.
Flag hard-coded colours, type, spacing, radius — these come from `design/tokens.json` via the generated accessors. New UI should also match the web gallery (`design/web/`).

### Check new UI concepts against the design system.
A component, pattern, or token worth reusing gets flagged for promotion to `design/`. Ask the user before promoting; one-off judgment calls need no action.

### Check accessibility.
Flag low contrast, small hit targets, unlabeled controls, animations that ignore reduced motion.

### Check the interaction, not just the code.
Does the flow make sense, are error and empty states handled, does the copy match `design/brand-voice.md`?

## Platform and compatibility

### Check persisted and protocol changes for backward compatibility.
Flag schema, store, or wire-format changes with no migration path for existing data.

## Docs

### Docs should match the style and tone of nearby docs.
Runbooks, for example, are usually short and action-oriented.

### Docs should only claim what's true and consistent with the change.
Flag statements that aren't apparent in the code diff.

### Docs should prefer a layout, table, or list over prose paragraphs.
The key is to make each doc feel immediately scannable by mixing media and using good spacing instead of long blocks of prose.

### Docs should state requirements concretely: which version, via which tool.

### Docs should explain the product and codebase from the outside in.
Flag implementation inventories, low-level walkthroughs better expressed in code, and additions whose length outweighs their value to a newcomer; start with what readers need to understand or use.

### Docs should reflect meaningful changes for readers.
Update affected `docs/src/` pages on the same branch when understanding or usage changes; judge new sections and pages by reader need, with space proportional to their importance.

### Required recurring steps should fit existing workflows.
Flag avoidable manual steps and stale pi guidance when commands or release procedures change.

## Code

### Two values that always vary together should be one concept.
Flag parallel flags, enums, and params.

### Code should be the simplest thing that works.
Flag unnecessary indirection that could be achieved more simply.

### Reuse existing mechanisms when they meet the requirement.
Check platform, library, and project mechanisms before adding custom machinery or a parallel implementation of the same behaviour.

### Shared paths should stay provider-neutral.
Keep provider-specific behaviour in adapters or configuration; flag provider-specific branches and types leaking into shared paths.

### Code should keep options open.
Flag abstractions or interfaces built for a use case that doesn't exist yet. Sticky decisions (persisted schemas, protocol contracts) are the exception.

### Function names should describe behaviour in the domain, not the mechanism.
Extracted helpers are the usual offenders.

### Defaults should never silently point at production.
Prefer failing loudly on unknown config.

### Code shouldn't carry debug logging left over from the branch.
Scan added lines for `print(`, `NSLog`, `plog`, `dump(`.

### Code shouldn't be temporary.
It's worth doing it right. If something needs to change later, there should be a gitlab issue tracking it.

### Prompt text should live in `design/prompts/`.
Shared app guidance and behavioral prompts belong in the Jinja templates compiled into Swift.
Tool descriptions and result/error/warning messages tied to the tool contract stay beside its implementation.
Kickoff and guidance text for the pi extension is its own kind of prompt: compositions live in `workflow/*-handoff.ts`, guidance in `.pi/guidance/`.

### Agent guidance should live at its point of use.
Facts explain concepts, skills explain workflows, tools explain usage, and hints or results supply situational instructions; flag duplication across layers.

## Security and privacy

### Check the change fits local-first, privacy-preserving architecture.
Flag off-device data, telemetry, or centralization that `docs/src/philosophy.md` and `privacy.md` don't cover.

### Check security basics.
Secret storage, platform TLS, no home-rolled crypto, input validated on the way in.

### Check new dependencies are vetted before they merge.
A license we can ship, no known vulnerabilities.

## Compliance

### Check new dependencies are recorded.
Record dependencies in the source project's `LICENSES/` inventory; dependencies shipped in the iOS app also need an in-app licenses entry (`LicenseEntry.swift`; see `LICENSES/eigin_ios.md`).

### Check the change against `docs/src/compliance/`.
If it contradicts a claim (GDPR, AI Act, App Store, CASA), the change gets fixed. If the claim is stale, flag the doc for human review.

## Tests

### Tests should assert behaviour, not specific config values.
Flag exact-match assertions over catalogs and fixtures.

### Tests should be outside-in.
Drive the thing from its outer layer. Flag tests that reach into internals instead of exercising the public entry point.

### Tests shouldn't fake everything in reach.
Fake at the boundary, to trigger upstream conditions the test needs or to stand in for what's slow or unavailable. Ideally, the majority of parts inside the system under test should be real.

## Example output

```markdown
**Must**

- `Sources/Chat/Views/Conversation/FeedIntent.swift:5` — "Replaces the old item-diffing
  approach, which used to infer intent from list changes." Comments should describe the
  code as it is now. Cut to what the enum is for today.

- `src/eigin_relay/config/models.toml:34` — `glm-5.2` is an alias of `glm-5.3` here, but
  `docs/src/relay/models.md:12` calls it a separate option. Docs should only claim what's
  true and consistent with the change.

**Should**

- `Sources/Chat/Views/Conversation/FeedScrollCoordinator.swift:101` — `resolveAppend` and
  `AppendOutcome` name the mechanism. Behaviourally these are "anchor a page" and "pin a
  new send".

**Consider**

- `Sources/Chat/Utilities/MessageWindow.swift:341` — six-line comment above a one-line
  guard. The second half restates the condition.
```

Nothing to flag is a normal result: say `LGTM — nothing to flag.` and stop.

## SDK structure and usage

- Name domain concepts explicitly, including private types; distinguish callback handles, operations and streams.
- Keep module declarations as catalogs; put implementation and shared types in focused files.
- Express multi-step work through named helpers and visible sections; consider splitting files beyond 150–200 lines by responsibility.
- Use `*SDKConversion` for new host-to-SDK value mapping; retain existing host APIs until their consuming domain moves.
- Keep provider behavior tests at the injected HTTP boundary; host tests cover host-specific contracts rather than repeating provider semantics.
- Keep Rust tests inline in the file under test or in a `tests/` subdirectory with a catalog-only `mod.rs` and one file per domain; flag sibling `tests.rs` and `*_tests.rs` files beside implementation modules.
- Explain SDK concepts and consumer workflows in published docs; keep module comments brief and avoid standalone implementation inventories.
- Keep migration records focused on structural choices and reusable lessons; track verification gates explicitly without long execution logs.

- Keep introductory SDK pages short and outside-in: purpose, how to use it, and links; put transport mechanics beside the implementation.
- Name the SDK as the owner of behavior; mention Rust only when the implementation language matters.
