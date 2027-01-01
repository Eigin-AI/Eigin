# Weaver prototype findings

These experiments inform the plan. The mobile and scheduling trials used the local #570 checkout based on `86c127af` with uncommitted changes. The question experiment is preserved separately. None of these trials establishes live support on `main`.

## Direction and collaboration

**Track finding:** Collaboration takes priority over the old idle-restart suggestion. Show which earlier request a change replaces.

The goal stayed the same when the immediate priority changed. A fresh reader had to distinguish the superseded storage request from current work. [Recovery evidence](https://code.eigin.ai/dev/eigin/-/issues/585#note_9962)

- **Harness candidate:** A wake conveys status. It grants no authority and cancels no existing duty. A blanket stop stalled work for over 20 minutes. [Observation](https://code.eigin.ai/dev/eigin/-/issues/585#note_9960)
- **Harness candidate:** Check what a person can finish and see. Recovery trials still required manual relay. Verify that Daniel can ask for a revision and see what Ops understood inside the viewer. [Relay](https://code.eigin.ai/dev/eigin/-/issues/585#note_9965) · [Restart](https://code.eigin.ai/dev/eigin/-/issues/585#note_9969)

## Review guardrail decisions · #585 / !448

**Observation:** Daniel had to repeat decisions and run commands during delivery. I described a one-time merge permission as available before checking whether it existed. I also presented some requests for confirmation as requirements without identifying the governing rule. The runtime denied `git merge`; that denial alone did not establish which other actions required approval.

**For later review:** Compare each refusal and repeat request with the policy, runtime result and authority already in effect at that moment. Cover conflict edits, ordinary commits and pushes, cloud CI and marking an MR ready. Distinguish an enforced denial, a written restriction, missing evidence and a precaution I chose. Record unnecessary handoffs and any genuinely missing controls separately. Test whether the agent can explain the specific restriction and complete the permitted work without asking twice.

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

## Delivery scope and worktree lifetime · #585

**Observation:** Daniel lost the overview of what was running, what could merge and which worktrees could close. At the delivery review, four MRs were open and five of eight Weaver worktrees held 169 modified or untracked files. The running dashboard had advanced beyond its local commit. The older reply MR overlapped the current Inbox, so deciding what to merge required comparing behavior across branches.

**For later review:** Try grouping changes by independently usable outcome. At each live rollout, record the tested commit or unpublished delta, related MRs, any work it replaces and what still requires the worktree. Compare time to review and close worktrees, repeated verification and conflicts. This case does not establish that one large MR is faster.

## Structured questions

**Can Ops answer a routine question without driving a terminal?** Yes, in an isolated fixture. A separate client answered a synthetic question over a Unix socket. The real Pi dialog and worker were not connected.

[Experiment and tests at 26e432ff](https://code.eigin.ai/dev/eigin/-/tree/26e432ffa1583e6a81ea12f1d2fcd4aedbe65431/tools/experiments/weaver-questions) · [Production work #575](https://code.eigin.ai/dev/eigin/-/work_items/575)

- [x] A single resolver accepted at most one result per live invocation. Local input, delegated replies, cancellation and shutdown competed for that result. The test launcher supplied identity and scoped grants. No result established human approval.
- [x] After losing a receipt, the client queried the original request and recovered the result without repeating completion. A new runtime or an evicted receipt returned unknown. Keep the duty open in that case.
- [x] A long-running question exposed a retention bug: 32 later questions finished first, then the original answer lost its receipt immediately. Keeping the last 32 **settlements** instead of the last 32 opened questions fixed the retry. All 17 tests passed.

**Before live use:** Establish who can issue and revoke delegation and how credentials stay out of worker reach. The fixture used mutually authenticated TLS with temporary test identities. It did not demonstrate isolation between processes running as the same user. Keep remote answers off until that boundary is verified. Test the original dialog alongside a real client, including disconnects, disposal and worker resumption. A receipt alone cannot prove the worker continued. The production transport remains open.

## Squash merges in a stack · #585 / !449–!454

**Observation:** Daniel encountered three costs while landing the Weaver stack with mandatory squash merges:

- Base first: squash replaces the parent commit on `main`. Descendants still refer to the original parent, so later merges can conflict over changes already integrated. Resolving !450 after !449 briefly left the `read_input` call and signature out of sync.
- Head first: folding children into their parents preserves the code, but `main` shows one combined change. Tracing each change back to its MR requires following the links in GitLab. After !450 landed, #609–612 still showed as open.
- Either order: CI runs on the initial MR and can run again when integration changes its head or target. Budget for two runs per MR when planning a stack.

## Guardrail waits and apparent progress · #585 / #613

**Observation:** A tool call took more than four hours while the watcher saw Ops as busy. Daniel identified a guardrail wait. The worker had finished and was waiting for review. A busy session can be waiting for a decision. Track the reason and duration separately from progress. Preserve the guardrail and never treat an unresolved permission prompt as a blank editor.

## Orchestrator checks and final review · #585 / #607

**Observation:** The orchestrator spotted a risk of losing an unsent draft when the owner stopped. Daniel suggested focusing orchestrator checks on direction and user-visible requirements. Try the product directly when possible and practical. For #607, attach a dashboard, start a draft, stop the owner and check whether the text survives. At the end, a separate reviewer starts with clean context and examines the diff in detail for low-level defects.
