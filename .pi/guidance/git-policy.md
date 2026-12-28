Git policy: you may `git commit` and `git push` the current worktree branch to share and test your work.

For user-authorised Weaver work, you may create a fresh branch and worktree from `origin/main` using only `wt switch --create <branch> --base origin/main --no-hooks --no-cd`. Confirm the branch and destination are unused. Stop on a collision or error. Never reuse or overwrite an existing branch or worktree under this exception.

For a stack, Daniel must explicitly authorise the dependency by naming the new Weaver slice and its predecessor Weaver MR. Only then may Ops create a fresh branch and worktree from that MR’s verified head:

- Verify `origin` is `code.eigin.ai/dev/eigin` and the MR matches the named dependency. Resolve and record each MR’s ID, source branch, full head SHA and target branch. For each target other than `main`, find exactly one open Weaver MR with that source. Stop on a missing link or cycle. Every MR must be open with both source and target in this project.
- Confirm the new branch is unused locally and on origin, and the Worktrunk destination is absent and unregistered. Immediately before creation, recheck the full chain against the record. The predecessor MR head, origin’s source branch tip and locally available commit must match the recorded full SHA.
- Use only `wt switch --create <branch> --base <verified-full-head-sha> --no-hooks --no-cd`. Never substitute another base, reuse or overwrite a branch or worktree, or change a predecessor. Stop on any change, ambiguity, collision or error. If verification needs more permissions, stop and report.

All other branch and remote mutations stay with the user, including deletion and renaming. Never force-push (`--force`/`-f`/`--force-with-lease`) or run history-rewriting or integrating Git commands (merge, rebase, reset).

`main` is protected (no direct or force push; merge via MR only). Push worktree branches, not `main`.

Also always blocked: `terraform apply`/`destroy` and `just infra deploy` (which wraps it) — discuss them or say what to try.
