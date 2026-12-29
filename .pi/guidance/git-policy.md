Git policy: you may `git commit` and `git push` the current worktree branch to share and test your work.

For user-authorised Weaver work, you may create a fresh branch and worktree from `origin/main` using only `wt switch --create <branch> --base origin/main --no-hooks --no-cd`. Confirm the branch and destination are unused. Stop on a collision or error. Never reuse or overwrite an existing branch or worktree under this exception.

For a stack, Daniel must explicitly authorise the dependency by naming the new Weaver slice and its predecessor Weaver MR. Only then may Ops create a fresh branch and worktree from that MR’s verified head:

- Verify `origin` is `code.eigin.ai/dev/eigin` and the MR matches the named dependency. Resolve and record each MR’s ID, source branch, full head SHA and target branch. For each target other than `main`, find exactly one open Weaver MR with that source. Stop on a missing link or cycle. Every MR must be open with both source and target in this project.
- Confirm the new branch is unused locally and on origin, and the Worktrunk destination is absent and unregistered. Immediately before creation, recheck the full chain against the record. The predecessor MR head, origin’s source branch tip and locally available commit must match the recorded full SHA.
- Use only `wt switch --create <branch> --base <verified-full-head-sha> --no-hooks --no-cd`. Never substitute another base, reuse or overwrite a branch or worktree, or change a predecessor during stack creation. Stop on any change, ambiguity, collision or error. If verification needs more permissions, stop and report.

The original worker owns review fixes and conflict resolution on their own open MR, even with dependents. Creating a dependent branch gives no ownership of its predecessor. Ordinary fixes use the existing commit and push permission. Stop on drift, mixed ownership, ambiguous intent, missing permission or error.

- Before editing, verify ownership and a clean, isolated worktree and index on the exact MR source branch. Verify both MR branches and both `origin` URLs belong to `code.eigin.ai/dev/eigin`. Record the MR ID, source and target names and full live remote tip SHAs. The source must differ from the target and `main`. Local `HEAD` and the MR head must equal the recorded source tip.
- Only when active policy and runtime enforcement both permit it, the original worker may resolve an MR conflict by merging its current target into its source. Immediately beforehand, recheck the MR, branches, remote tips and clean state. Use only the exact locally verified target commit. Preserve unrelated work and both sides’ intent. If unclear, stop and report without discarding changes.
- Verify the final diff against the recorded target and inspect changes relative to the original source. For a conflict fix, require a single merge commit with the recorded source and target as its first and second parents. Limit manual edits to resolving the conflicts. Run relevant tests and MR checks on the exact result.
- Identify dependents. Immediately before publication, recheck ownership, MR, branches, remote URLs, both tips, clean state and tested `HEAD`. Publish only a non-force fast-forward from the recorded source tip to that exact source branch on `origin`. Verify the published MR and source SHA, unchanged target and downstream diffs, mergeability and CI. Report pending or failed checks. Never change another branch, retarget or accept an MR.

All other branch and remote mutations stay with the user, including deletion and renaming. Never force-push (`--force`/`-f`/`--force-with-lease`), rebase, reset or rewrite history. All integration outside the owner conflict exception above remains blocked.

`main` is protected (no direct or force push; merge via MR only). Push worktree branches, not `main`.

Also always blocked: `terraform apply`/`destroy` and `just infra deploy` (which wraps it) — discuss them or say what to try.
