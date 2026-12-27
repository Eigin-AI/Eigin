# Weaver prototype findings

These completed experiments used the local #570 checkout based on `86c127af` with uncommitted changes. They inform the plan. They do not establish that a fresh clone contains a working implementation.

## Mobile navigation

- [x] Observe two confirmed Eigin Pi sessions. The engineer used the mobile Herdr terminal and verified `g` reaches the selected conversation. Clamping selection at both ends stopped rapid cycling while scrolling.
- [x] Show an opt-in workflow stage and pending question. The engineer answered in Pi and the preview cleared. A separate cancellation trial also cleared the preview. Neither result grants approval.
- [x] Keep a worker-authored activity hint across tool batches. Clearing at the end of a tool batch made some hints disappear before the next refresh. After changing the lifetime, three successive snapshots showed the same activity, then a completed item replaced it.

**Open:** Prove reconnect and fresh installation without hard-coded addresses. Confirm behaviour across Herdr clients before generalising from this phone.

## Scheduled follow-up

- [x] W1: A sustained worker block produced one notice. Ops chose a routine verification and the worker completed it.
- [x] W2: After both sessions went quiet with pending work, a bounded watcher woke ops once. Ops reran tests and Clippy.
- [x] W3: Cancelling an observed question emitted one closure event. No approval was inferred.
- [x] W4: A 20-second deadline woke idle ops. Explicit hold and complete modes produced no wake.
- [x] A worker finishing a draft triggered an ops review. Ops requested missing content and verified the revision.

**Open:** The trials used temporary local delivery wrappers. A watcher exiting forgot the duty. Ordinary Pi input could not authenticate a sender or atomically protect concurrent typing. [Continuity](milestones/continuity.md) covers the next checks.
