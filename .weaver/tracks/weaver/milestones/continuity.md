---
requires: [direction]
---
# Keep responsibility across turns

**Failure to reproduce:** Ops verified a timer, reported success and stopped. The larger goal still had a next step, but nobody was waiting for it.

## Outcomes

- [x] Restart with an open duty. Recover its next action, owner, relevant event, fallback deadline and remaining budget without reading a transcript. [Cross-worktree restart test](../../../../src/eigin_weaver/tests/restart.rs) (#574).
- [x] A worker finishing at the deadline produces one follow-up. A busy ops session retains the overdue check. A missing check-in triggers a bounded reminder even if the worker is busy. [Local notice and restart tests](../../../../src/eigin_weaver/tests/restart/checkins.rs) (#576). Worker activity is independent of Ops availability.
- [ ] Human holds survive restart and suppress automatic starts and wakes in scope. Unknown budget or delivery state prevents blind retries. Independent work remains eligible.
- [ ] A worker message cannot impersonate human approval or overwrite a concurrent human edit. Demonstrate recovery after a crash between sending and recording a receipt.

## Work

Start with a local restart test for [shared work and local duties](https://code.eigin.ai/dev/eigin/-/work_items/572). Compare a private state file with SQLite before choosing a storage contract. Model active, waiting, human hold and complete as duty states, never track states.

Use [the heartbeat trials](../findings.md#scheduled-follow-up) to test bounded reminders. For the first rehearsal, display a pending notice until delivery can be verified. Resolve the [Pi control boundary](https://code.eigin.ai/dev/eigin/-/work_items/570) before delegating actions.
