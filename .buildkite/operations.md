# Buildkite operations

## Provider setup

- Repository: `https://code.eigin.ai/dev/eigin.git`; default branch: `main`.
- Use the GitLab Self-Managed provider for `https://code.eigin.ai` and the project's
  Buildkite integration. Enable push/MR events and commit statuses.
- Enable branch and MR-head builds; limit branch builds to `main`.
- Disable tags, forks, and merged-results builds.
- Set this pipeline-level filter:

  ```text
  build.pull_request.id == null || (build.branch != "main" && build.pull_request.repository == pipeline.repository)
  ```

Install [bootstrap.yml](bootstrap.yml) as the **pipeline settings steps**, replacing
`REPLACE_WITH_MAINTAINER_TEAM_SLUG` with the actual Buildkite maintainer team slug. Install it before uploading repository steps: they depend on its `mr-approval` key. Limit permission to unblock to the maintainer team in Buildkite;
verify with a non-maintainer account before rollout. Main bypasses this block.

In **Settings → Builds**, enable **Cancel Intermediate Builds** and **Skip Intermediate Builds** for `!main`.

## Access and secrets

Only maintainers may push same-repository MR branches, edit pipeline settings,
or create builds. Treat branch-writing automation credentials as maintainer
credentials. Keep external contributors on forks; do not grant Developer access
under this model. MR code can access both CLA tokens.

Store credentials directly in cluster secrets. Never log tokens or signature data.

| Secret | Scope |
| --- | --- |
| `CLA_READ_TOKEN` | Signatures-project Reporter token with `read_api` |
| `CLA_BOT_TOKEN` | Eigin-project Reporter token with `api`; no signatures-project access |
| `DOCS_GITLAB_TOKEN` | Eigin-project Developer token with `api` for Secure Files |
| `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_DEFAULT_REGION` | Docs publisher credentials |

CLA secret policy (supports rebuilds):

```yaml
- pipeline_slug: "eigin"
```

Docs/font/AWS secret policy:

```yaml
- pipeline_id: "<eigin-pipeline-uuid>"
  build_branch: "main"
  build_source: "webhook"
```

Keep main-source MRs excluded: secret policies cannot distinguish them from main
pushes. Record token expirations and owners. After recording a CLA signature,
retry the checker for the current MR head; stale heads fail closed.

## Runner setup and caches

- **Linux:** `linux-small` hosts run the [pinned images](scripts/linux-images.sh). Versions and each component have separate writable caches. Keep these out of credential-bearing jobs. The Postgres wrapper supplies a disposable database for both `DATABASE_URL` and `POOL_TEST_DATABASE_URL`.
- **macOS:** `macos-medium` needs Xcode 26.2 (17C52), iOS and watchOS 26.2 runtimes, the iPhone 17 Pro device type, Rust 1.99.1 and SwiftFormat 0.64.5. Provision Node.js 22.17+ with npm 10+ on the worker image (`brew install node@24` and add `$(brew --prefix node@24)/bin` to the agent PATH). The runner downloads pinned just and XcodeGen. Keep main and MR caches separate; update cache names when changing toolchains. Hosted iOS diagnostics are in the `logs/ios-ci/` build artifacts.
- **Reproduction:** `just ci --force` reruns selected suites. For an individual Linux suite, use `DOCKER_DEFAULT_PLATFORM=linux/amd64 LINUX_CACHE_DIR=eigin-relay-check bash .buildkite/scripts/run-linux-tests.sh relay` (also `postgres` or `sdk`). Use a new cache volume for cold-cache checks.
- **Publishing:** see [Docs releases](../docs/src/runbooks/docs-deployment.md).

## Required merge-gate verification

Before relying on this gate, verify these cases on a GitLab test MR. Local
regression tests cover selection and dependencies; provider status mapping and
GitLab merge enforcement require live verification. Keep auto-merge off until
a maintainer records the test MR URL, both head SHAs, Buildkite links and
observed GitLab merge eligibility for blocked, superseded and approved heads.

- Enable Buildkite's GitLab **Update commit statuses** and GitLab's **Pipelines
  must succeed** merge check. Confirm the required pipeline includes the external
  Buildkite status for the current MR head.
- With any MR awaiting approval, confirm GitLab reports a pending/running
  status and refuses merge. `blocked_state: running` must not produce success.
  If it does, add a dedicated required status before enabling this workflow.
- Approve the block. Confirm failure or cancellation leaves merging blocked,
  and successful tests allow merge once all remaining checks pass.
- Push a new head before and after a successful run. Confirm it requires fresh
  approval and tests. A late old-head result must not allow the new head to merge.
- Confirm **Cancel Intermediate Builds** and **Skip Intermediate Builds** are
  enabled for `!main`, and inspect superseded-build cancellation in practice.
- Verify a docs-only MR needs approval and succeeds without a macOS job. Verify a docs
  follow-up on an iOS-changing MR still requires tests.
- Confirm fork MRs cannot schedule application tests or access test caches.

After merge, verify docs publish while main waits for approval, then approve
application tests and confirm newer main builds preserve older approvals.
