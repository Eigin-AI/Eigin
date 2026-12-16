# Merge stage

Open the GitLab MR, address review comments, and hand off the tested revision.

## SDK migration check

Before opening an MR and again after review, ask whether planning, implementation, tests or feedback changed an SDK migration decision or revealed a reusable lesson. If so, update `docs/plans/145-sdk-migration.html` in the same MR before final checks. Link evidence in the Agent insights. Update the Human overview only when ownership, priorities or a decision changes. Skip routine progress and duplicate notes.

## Open the MR

1. Fetch the target branch. Run `just ci --base origin/<target>` and confirm the tested branch is pushed. Report any failed or unavailable check before opening the MR.
2. Draft the MR description — use `.gitlab/merge_request_templates/Default.md` as a starting point and `.pi/guidance/mr-example.md` for length and tone. Omit empty or redundant sections.
    - Always put the issue-closing line first: `Closes #123` (use the actual issue number). Include all issues this MR closes. If no issue exists, omit the line; never invent an issue or leave a placeholder.
    - Keep it short, direct, readable, and clear. Describe in plain language what the MR is for, what it does, and anything noteworthy for review.
    - Explain the purpose once. Use a few relevant bullets where helpful; leave implementation detail to the code.
    - No design history, no decision log, and no notes about the automated fresh-eyes review, its rounds, findings, or verification. Describe meaningful resulting changes directly, without narrating the review process.
    - Avoid referencing gitignored artifacts such as in `.pi/plans/` and `.pi/mr/`.
3. Save to `.pi/mr/<issue#>-<work-name>.md` (e.g. `162-auto-activating-skills.md`; drop the issue# if none).
4. Create the MR (project: dev/eigin on code.eigin.ai):
   `glab mr create --title "..." --description "$(cat <path>)" --source-branch <branch>`
    - EVERY MR title MUST use Conventional Commits form: `type: summary` or `type(scope): summary` (with `!` before `:` for breaking changes). This is required for every MR, including drafts.
    - Pick the type from what the MR actually does (`feat`, `fix`, `refactor`, `chore`, `docs`, `test`, …). Use a scope when it helps. Write a short, lowercase, imperative summary.
    - Good: `feat: disclose tool payloads in permission prompts`, `fix(sdk): preserve tool call order`, `docs: clarify planning guidance`.
    - Before creating the MR, check the title format and confirm the description starts with `Closes #<issue>` when an issue exists. Apply the same rules when updating an existing MR.
    - Check `glab label list` for the right tags.
5. Open it for the user: `glab mr view --web` (on the current branch).

## Review loop

Repeat until the user merges:

1. wait_for_user (prompt "Review the MR and leave comments"; confirmLabel "Pull my comments").
2. Pull unresolved comments — PAGINATE so none are missed:
   `glab api projects/:id/merge_requests/:iid/discussions --paginate`
   (get the iid via `glab mr view --output json` on the current branch).
   Turn actionable comments into tasks (add_tasks) so they stay in context.
3. Fix what's directly fixable and resolve those threads (the user can reopen).
4. Answer questions in-thread via
   `glab api ...merge_requests/:iid/discussions/:id/notes`, prefixing replies with "**Agent**:".
5. Summarize anything left in chat. Resolve each task as its thread is handled.

## After review

1. Fetch the MR target and run `just ci --base origin/<target>` on the final clean worktree.
2. If a check fails or cannot run, report the suite and log path. Stop there.
3. Confirm local HEAD matches the pushed MR head. Hand off the MR link, tested SHA and suite results. Flag any outstanding [cloud gate verification](../../.buildkite/operations.md#required-merge-gate-verification).
