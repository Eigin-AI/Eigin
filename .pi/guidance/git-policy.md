Git policy: you may `git commit` and `git push` the current worktree branch to share and test your work.

For user-authorised Weaver work, you may create a fresh branch and worktree from `origin/main` using only `wt switch --create <branch> --base origin/main --no-hooks --no-cd`. Confirm the branch and destination are unused. Stop on a collision or error. Never reuse or overwrite an existing branch or worktree under this exception.

All other branch and remote mutations stay with the user, including deletion and renaming. Never force-push (`--force`/`-f`/`--force-with-lease`) or run history-rewriting or integrating Git commands (merge, rebase, reset).

`main` is protected (no direct or force push; merge via MR only). Push worktree branches, not `main`.

Also always blocked: `terraform apply`/`destroy` and `just infra deploy` (which wraps it) — discuss them or say what to try.
