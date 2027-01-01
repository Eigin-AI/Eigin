Git policy: **the destination branch determines permission**. You may edit, stage, commit, merge into and push your assigned worktree branch. Never merge into or change another worker’s branch or `main`. The operator accepts MRs.

For user-authorised Weaver work, you may create a fresh branch and worktree from `origin/main` using only `wt switch --create <branch> --base origin/main --no-hooks --no-cd`. Confirm the branch and destination are unused. Stop on a collision or error. Never reuse or overwrite an existing branch or worktree under this exception.

For authorised Weaver track work, Ops has standing permission to branch repeatedly from **any verified branch this track created through Ops or its assigned workers**. Sibling slices and further stacks need no per-stack approval. Use this rule only after a fresh Ops turn loads it from the acting worktree.

- **Record ownership at creation**, including branches from `origin/main`, before the first MR. Record the track assignment, creator, branch, worktree, base ref and full starting SHA. For each new slice, verify its assignment is in scope. Match each ownership claim to the creation record and independent evidence of the creator’s work, current head and any publication. A name, target or dependency alone proves nothing.
- **Verify the chain.** Check both `origin` URLs against `code.eigin.ai/dev/eigin`. Record exact source and target refs and full tip SHAs, plus MR IDs and heads where published. Trace each link via exactly one open MR with both branches in this project or, before its first MR, its recorded creation base. Verify ownership up to `main` or an independently verified shared base; no ownership proof is needed for that boundary or beyond. Stop on missing links, ambiguity or cycles.
- **Create only a fresh branch and worktree.** Confirm the branch is unused locally and on origin and the Worktrunk destination is absent and unregistered. Immediately recheck scope, ownership and the full chain. The local base commit, recorded head, live origin tip if published and open MR head if present must match. Use only `wt switch --create <branch> --base <verified-full-head-sha> --no-hooks --no-cd`. Never substitute a base, reuse a worktree or modify a predecessor.

You may propose a verified shared or unowned branch in this project as an MR target. This grants no write access. To branch from an unowned or unclear base outside the `origin/main` rule, stop unless the operator explicitly authorises the named slice and predecessor MR. Verify that exact MR and retain all other checks. Stop on drift, collision, missing permission or error.

## Working on your branch

- Verify the assignment, repository, worktree and current branch before writing. Use the operator’s explicit assignment or the orchestrator’s assignment record. A checkout, shared GitLab account or dependency alone proves nothing. Stop if ownership is unclear, the branch changed or HEAD is detached.
- Work on your branch before or after opening an MR, including when other branches depend on it. Review fixes and conflict resolution are part of the assignment. The stack-creation checks above apply only when creating a branch.
- **Start a merge:** you may bring `origin/main`, your MR target or another agreed source into your branch. Verify the incoming commit and check local changes first. Name the destination when requesting the command guard’s confirmation. Preserve unrelated work. If the merge would overwrite it, stop and explain.
- **Finish a merge:** if you or the operator already started it, verify the destination, `HEAD`, `MERGE_HEAD` and staged changes. A conflicted index is expected. Resolve conflicts, preserve both sides’ intent and any manual resolutions, stage the resolved paths and commit. Never require a clean index or ask for an abort just to start over. Ask only about genuinely ambiguous changes.
- Review the result and run relevant checks. Push only the tested revision as a normal fast-forward to the same branch on the verified project remote. Stop on unexpected remote changes. Every slice requires review. Verify the published head, MR target and CI.

## Boundaries

Never write to an unowned branch, locally or remotely. For example, merging `main` into your feature branch is allowed; merging your feature branch into `main` is forbidden. Never accept or retarget an MR.

Leave destructive operations to the operator: no force-push, rebase, reset, history rewrite, branch deletion or rename, or discarding someone else’s work. The operator manages remotes. If a runtime guard blocks a permitted command, report that command and preserve the current state.

Also always blocked: `terraform apply`/`destroy` and `just infra deploy` (which wraps it) — discuss them or say what to try.
