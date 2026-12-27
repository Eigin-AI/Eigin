# Weaver · Engineering intent

**Scale human engineering intent.** An engineer should be able to direct several tracks while thinking deeply about one problem at a time. If more work lands but the engineer loses their understanding of the system, Weaver has failed.

Today, starting several Pi sessions turns into competing plan reviews, manual tests and requests for decisions. Each worker sees its own blocker. Only the engineer sees which interruption can wait. Weaver should take over that coordination while preserving the conversations where engineering judgement matters.

## Goals

These describe what should improve for the engineer. The plan can change without changing them. The checks are questions to try in real sessions, not automatic acceptance gates.

### Protect focus

Let the engineer choose one thread and stay with it. Group related requests across workers. Distinguish urgency from importance: a serious production problem should interrupt, a conflict affecting tomorrow can usually wait. A fully stalled track deserves visibility. A single blocked task can wait while independent work proceeds.

**Check:** During a 45-minute review, how often did the engineer switch tracks just to keep another worker busy? Aim for no more than one or two track changes an hour. [Attention](milestones/attention.md) · [Rehearsal](milestones/rehearsal.md)

### Preserve understanding

Keep the codebase close to the engineer’s mental model. Explain changes to system context, containers and component responsibilities before showing code. A new owner for authentication may matter more than thousands of lines implementing a familiar integration. Slow down when the unseen changes would make the next decision harder.

**Check:** After a short morning briefing, can the engineer locate a likely fault and explain where the next feature belongs? Can they identify what still needs device testing? [Attention](milestones/attention.md) · [Rehearsal](milestones/rehearsal.md)

### Delegate repetition

Collaborate closely on the goal, milestone and first implementation. Once a pattern is approved, delegate repetitions within agreed limits. If provider five breaks the abstraction, investigate alternatives and explain the mismatch. Stop dependent work before introducing an exception or changing the architecture.

**Check:** Can the next familiar integration proceed without another planning interview? Does a genuinely new design choice get back to the engineer before it spreads? [Isolation](milestones/isolation.md) · [Rehearsal](milestones/rehearsal.md)

### Keep commitments

An open responsibility needs a next action, an event to wait for with a fallback time, or a specific human hold. Finishing a worker session or a successful timer test can leave the larger goal unfinished. The engine should notice missing follow-ups even when both conversations go quiet.

**Check:** Leave ops idle after an intermediate result. Does it return to the outstanding decision once, without repeated reminders or model calls on every tick? Does a human hold stay quiet after restart? [Continuity](milestones/continuity.md)

### Learn from feedback

Turn repeated comments on naming, module boundaries, semantics and review quality into small, relevant proposals. Preserve useful findings from discarded experiments. Another contributor should be able to inherit the accepted guidance and its rationale without access to the original engineer’s session.

**Check:** After approving a module convention, does the next relevant task follow it? Does an unrelated task avoid loading it? Can a second Mac recover the reason from the repository? [Learning](milestones/learning.md)

## Constraints

These boundaries apply across milestones. Stop affected work and ask before changing them.

- **Human authority.** Engineers approve goals, milestones, architectural changes and lasting conventions. A blocking check needs separate approval. Route routine workflow choices to ops first. A closed question, a worker message or a merged plan cannot grant permission.
- **Steering.** Honour scoped pauses and vetoes immediately. Report which workers actually stopped and which remain unconfirmed. Keep explicit holds until a human releases them. A missing acknowledgement is not evidence of cancellation.
- **Evidence.** Judge risk by impact, reversibility, novelty and demonstrated confidence. Respect extra limits set by the engineer. Tie evidence to the revision and surface tested. A simulator recording cannot substitute for a required physical-device check.
- **Isolation.** Keep credentials and session material local. When a check cannot run safely, record the gap. Never expand permissions to finish it. This plan authorises neither unattended production execution nor automatic merging.
- **Compute.** Respect model choices and authorised limits. Track API spend against the daily budget or subscription pace against reset. Stop before buying capacity or switching to a paid fallback. Use deterministic checks for routine monitoring.

## Preferences

Use these defaults when several approaches satisfy the constraints. Personal display choices can vary by engineer.

- **Brief first.** Make the morning update readable or listenable in about five minutes. Start with what changed, surprises and decisions. Offer diagrams, pseudocode, recordings and the diff on demand.
- **One conversation for coordination.** Plan and prioritise with ops. Reach the original worker for detailed review. Allow steering in that conversation and preserve the return point. Keep numbered rows stable when attention changes.
- **Prepare review.** Run relevant local CI and code-health checks first. Split long review criteria by concern and consolidate findings. Prefer a reviewable unit that explains one change in behaviour or responsibility.
- **Small learning batches.** Aim for 15–30 minutes of review. Prefer a good example or a targeted instruction over a larger global prompt. Propose consolidation when rules overlap.

## Scope

Build for Eigin on a local Mac first. Share the track through Git, coordinate people manually or through GitLab, and let each machine select its own work. Defer distributed claims, cloud workers and a general-purpose product. See the [track overview](README.md) for current technical choices and the [interview brief](../../../docs/plans/weaver.html#brief) for background.
