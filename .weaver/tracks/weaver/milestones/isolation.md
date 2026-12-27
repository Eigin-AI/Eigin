---
requires: [direction]
---
# Establish the worker boundary

## Outcomes

- [ ] A worker and its children can edit the assigned checkout. Demonstrate denied access to private markers and sibling worktrees, denied writes to shared Git metadata and denied unapproved network access using dummy data and working controls.
- [ ] Verify child exit on cancellation. List checks that require separate approval or an isolated host, including device and credentialed tests.

## Work

Choose a disposable macOS environment for [#571](https://code.eigin.ai/dev/eigin/-/work_items/571). Follow the [boundary matrix](../../../../docs/plans/weaver.html#isolation-plan). Earlier observer tests were unsandboxed. Defer real credentials and worker-modified host scripts.
