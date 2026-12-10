# Buildkite CI

Run `just ci` before opening an MR and after review fixes. After review, **Run cloud CI** starts an independent Buildkite pass on that MR head. Each new commit needs fresh approval.

## Local MR checks

| Command | Purpose |
| --- | --- |
| `just ci --plan` | Preview the selected suites and reusable results. |
| `just ci` | Run outstanding suites; see `logs/ci/<run>/summary.log` and the per-suite logs. |
| `just ci --base origin/<target>` | Compare with an explicit target ref after fetching it. |
| `just ci --force` | Run selected suites even when a previous pass matches. |

Install **Python 3.11+** as `python3`. Linux suites need Docker with `linux/amd64` support; Postgres also needs GNU `timeout`. iOS requires a Mac with Xcode 26.x, iOS and watchOS 26.2 runtimes, SwiftFormat and rustup. See [development setup](../docs/src/contributing/build-from-source.md#prerequisites).

Local and hosted CI use the [same selection rules](scripts/ci_selection.py) for Versions, CI regressions, relay, Postgres, SDK and iOS. Local selection includes uncommitted changes and non-ignored untracked files. The target defaults to the open MR target (`glab`) or `origin/HEAD` before MR creation. An unknown comparison selects all suites.

Successful local checks are reused when their inputs and toolchain match. SDK and iOS passes expire after 24 hours because external packages can change. iOS also requires the same saved Swift package resolution.

Each worktree keeps its local CI state in `.ci/`. Remove that directory for a cold start. Removing the worktree also removes its cache. If older runs left a cache at `~/.cache/eigin-local-ci/`, you can remove it separately once those runs have stopped.

## Cloud checks

- **MR:** the approval gate precedes the upload, so no runner starts during review. After approval, selected suites run alongside CLA. A prose-only MR still checks CLA.
- **Main:** Versions and CI regressions gate docs publishing. Linux and iOS application tests wait for a separate approval.
- **Auto-merge:** enable it only after [live gate verification](operations.md#required-merge-gate-verification) is recorded.

For provider setup, access policies, caches and rollout checks, see [Buildkite operations](operations.md).
