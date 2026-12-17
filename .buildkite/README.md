# Buildkite CI

Run `just ci` before opening an MR and after review fixes. After review, **Run cloud CI** starts an independent Buildkite pass on that MR head. Each new commit needs fresh approval.

## Local MR checks

| Command | Purpose |
| --- | --- |
| `just ci --plan` | Preview the selected suites and reusable results. |
| `just ci` | Run outstanding suites; see `logs/ci/<run>/summary.log` and the per-suite logs. |
| `just ci --base origin/<target>` | Compare with an explicit target ref after fetching it. |
| `just ci --force` | Run selected suites even when a previous pass matches. |

Install **Python 3.11+** as `python3`, just, Node/npm and Rust 1.99.1 via rustup. For SDK checks install LLVM (`brew install llvm` on macOS), then run `rustup component add --toolchain 1.99.1 rustfmt clippy` and `rustup target add --toolchain 1.99.1 wasm32-unknown-unknown`. Only Postgres needs Docker. iOS requires a Mac with Xcode 26.x, iOS and watchOS 26.2 runtimes and SwiftFormat. See [development setup](../docs/src/contributing/build-from-source.md#prerequisites).

Local checks compile on the host. Local iOS checks generate Swift bindings and package only the iOS simulator library for the host architecture. Local CI syncs generated inputs by checksum into a stable Xcode directory and runs the `Eigin` scheme that hosts the unit tests. Buildkite also builds `EiginDev`, verifies Linux and builds the full Apple framework for devices, simulators and macOS. Run local CI only on trusted changes: repository scripts and builds run with your user permissions.

Local and hosted CI use the [same selection rules](scripts/ci_selection.py) for Versions, CI regressions, relay, Postgres, SDK and iOS. Local selection includes uncommitted changes and non-ignored untracked files. The target defaults to the open MR target (`glab`) or `origin/HEAD` before MR creation. An unknown comparison selects all suites.

Successful local checks are reused when their inputs and toolchain match. SDK and iOS passes expire after 24 hours because external packages can change. iOS also requires the same saved Swift package resolution.

### Sharing local CI across worktrees

One `just ci` runs per user. Waiting callers show the active worktree and check every ten seconds. Ctrl-C cancels your request. `--plan` skips the queue. The summary records queue time separately.

- `EIGIN_CI_JOBS=3` limits Cargo and Xcode build jobs. It does not cap total processes or test threads.
- `EIGIN_CI_CACHE_GIB=25` sets the shared build budget. CI evicts the least recently used build directories before and after each executed check. A running build can temporarily exceed the limit.
- `EIGIN_CI_RESERVE_GIB=20` sets the minimum free space before a check starts. CI reports the shortfall if eviction cannot free enough space.

Set positive whole numbers in the environment, e.g. `EIGIN_CI_JOBS=2 just ci`. The budget covers `~/.cache/eigin/local-ci/build/` only. It excludes logs, source snapshots, system package caches, Docker and ordinary development builds. Each worktree keeps pass records in `.ci/`; `--force` bypasses them and still uses compiled artifacts.

When **all** local CI runs are idle, inspect old outputs with `du -sh .ci/build ~/.cache/eigin-local-ci`. Remove those legacy directories in each affected worktree or home directory if no older runner needs them. To start with cold shared builds, remove only `~/.cache/eigin/local-ci/build/` while idle and run `just ci --force`. Leave the lock file in place.

## Cloud checks

- **MR:** the approval gate precedes the upload, so no runner starts during review. After approval, selected suites run alongside CLA. A prose-only MR still checks CLA.
- **Main:** Versions and CI regressions gate docs publishing. Linux and iOS application tests wait for a separate approval.
- **Auto-merge:** enable it only after [live gate verification](operations.md#required-merge-gate-verification) is recorded.

For provider setup, access policies, caches and rollout checks, see [Buildkite operations](operations.md).
