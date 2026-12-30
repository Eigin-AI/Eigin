Git policy: you may `git commit` and `git push` the current worktree branch to share and test your work.

For user-authorised Weaver work, you may create a fresh branch and worktree from `origin/main` using only `wt switch --create <branch> --base origin/main --no-hooks --no-cd`. Confirm the branch and destination are unused. Stop on a collision or error. Never reuse or overwrite an existing branch or worktree under this exception.

For authorised Weaver track work, Ops has standing permission to branch repeatedly from **any verified branch this track created through Ops or its assigned workers**. Sibling slices and further stacks need no per-stack approval. Use this rule only after a fresh Ops turn loads it from the acting worktree.

- **Record ownership at creation**, including branches from `origin/main`, before the first MR. Record the track assignment, creator, branch, worktree, base ref and full starting SHA. For each new slice, verify its assignment is in scope. Match each ownership claim to the creation record and independent evidence of the creator’s work, current head and any publication. A name, target or dependency alone proves nothing.
- **Verify the chain.** Check both `origin` URLs against `code.eigin.ai/dev/eigin`. Record exact source and target refs and full tip SHAs, plus MR IDs and heads where published. Trace each link via exactly one open MR with both branches in this project or, before its first MR, its recorded creation base. Verify ownership up to `main` or an independently verified shared base; no ownership proof is needed for that boundary or beyond. Stop on missing links, ambiguity or cycles.
- **Create only a fresh branch and worktree.** Confirm the branch is unused locally and on origin and the Worktrunk destination is absent and unregistered. Immediately recheck scope, ownership and the full chain. The local base commit, recorded head, live origin tip if published and open MR head if present must match. Use only `wt switch --create <branch> --base <verified-full-head-sha> --no-hooks --no-cd`. Never substitute a base, reuse a worktree or modify a predecessor.

You may propose a verified shared or unowned branch in this project as an MR target. This grants no write access. To branch from an unowned or unclear base outside the `origin/main` rule, stop unless Daniel explicitly authorises the named slice and predecessor MR. Verify that exact MR and retain all other checks. Stop on drift, collision, missing permission or error.

Every slice requires review. Before publication, recheck the assignment, source, target and recorded tips for drift. Verify the published source SHA and MR target. Daniel authorises merges; never auto-accept.

The original worker owns review fixes and conflict resolution on their own open MR, even with dependents. Creating a dependent branch gives no ownership of its predecessor. Ordinary fixes use the existing commit and push permission. Stop on drift, mixed ownership, ambiguous intent, missing permission or error.

- Before editing, verify ownership and a clean, isolated worktree and index on the exact MR source branch. Verify both MR branches and both `origin` URLs belong to `code.eigin.ai/dev/eigin`. Record the MR ID, source and target names and full live remote tip SHAs. The source must differ from the target and `main`. Local `HEAD` and the MR head must equal the recorded source tip.
- Only when active policy and runtime enforcement both permit it, the original worker may resolve an MR conflict by merging its current target into its source. Immediately beforehand, recheck the MR, branches, remote tips and clean state. Use only the exact locally verified target commit. Preserve unrelated work and both sides’ intent. If unclear, stop and report without discarding changes.
- Verify the final diff against the recorded target and inspect changes relative to the original source. For a conflict fix, require a single merge commit with the recorded source and target as its first and second parents. Limit manual edits to resolving the conflicts. Run relevant tests and MR checks on the exact result.
- Identify dependents. Immediately before publication, recheck ownership, MR, branches, remote URLs, both tips, clean state and tested `HEAD`. Publish only a non-force fast-forward from the recorded source tip to that exact source branch on `origin`. Verify the published MR and source SHA, unchanged target and downstream diffs, mergeability and CI. Report pending or failed checks. Never change another branch, retarget or accept an MR.

All other branch and remote mutations stay with the user, including deletion and renaming. Never force-push (`--force`/`-f`/`--force-with-lease`), rebase, reset or rewrite history. All integration outside the owner conflict exception above remains blocked.

`main` is protected (no direct or force push; merge via MR only). Push worktree branches, not `main`.

Also always blocked: `terraform apply`/`destroy` and `just infra deploy` (which wraps it) — discuss them or say what to try.
