---
archived: false
milestones: [direction, attention, continuity, isolation, rehearsal, learning]
---
# Weaver

**Goal:** Keep well-defined Eigin engineering work moving while an engineer can concentrate on one decision at a time and still understand what changed.

**Success:** During a focused review, one task can pause on a design question while another progresses. Afterwards the engineer can explain what changed, what remains unverified and where to intervene. An unanswered question stays open across restarts.

## Route · Ops suggestion

**Next:** Agree one change of direction with Ops here.
**Why:** Tasks can progress toward the wrong priority.
**Then:** Carry the correction into the next assignment.
**Later:** Check what changed when Daniel returns.

[What we learned](findings.md#direction-and-collaboration)

## Live overview

From the checkout root, open the viewer:

```sh
cargo run --locked --manifest-path src/eigin_weaver/Cargo.toml -- live
```

Use **t** for tracks, **m** for Goals & Plan (including milestones and discussion), **i** for the full goal, arrows to select, **Enter** to open and **Esc** to go back. **1–9** open tasks directly. **q** quits. The viewer refreshes about once a second.

[Viewer guide: isolated demo and optional Herdr bindings](../../../src/eigin_weaver/viewer.md)

## Engineering intent

[Protect focus](intent.md#protect-focus) · [Preserve understanding](intent.md#preserve-understanding) · [Delegate repetition](intent.md#delegate-repetition) · [Keep commitments](intent.md#keep-commitments) · [Learn from feedback](intent.md#learn-from-feedback)

When throughput competes with the engineer’s ability to follow or steer the work, slow down. Read the [constraints](intent.md#constraints) before delegating and use the [preferences](intent.md#preferences) to choose between safe alternatives.

## Plan

| Milestone | What it establishes |
| --- | --- |
| [Direction](milestones/direction.md) | Agree on the engineering model and its limits. |
| [Attention](milestones/attention.md) | Find the next decision and reach its author from a phone. |
| [Continuity](milestones/continuity.md) | Retain responsibility after a turn ends. |
| [Isolation](milestones/isolation.md) | Establish what workers can safely do on a Mac. |
| [Rehearsal](milestones/rehearsal.md) | Demonstrate two tracks under supervision. |
| [Learning](milestones/learning.md) | Turn repeated feedback into approved guidance. |

## Current design decisions

- GitLab holds the backlog. Reviewed plans and outcomes travel with code. Each Mac chooses its own working set. Engineers coordinate manually or through assignments. This supersedes the [early single-Mac rehearsal assumption](../../../docs/plans/weaver.html#rehearsal) for track ownership. A running attempt remains local.
- Build the Eigin-specific Rust application under `src/eigin_weaver/`. Keep the engine independent of the Clap CLI and Ratatui client. Use Herdr to reach Pi directly. Rich web views are optional.

## Evidence and scope

The [design brief](../../../docs/plans/weaver.html#brief) records the interviews. [Prototype findings](findings.md) record local observations separately from outcomes available on `main`. The later milestones are proposals for discussion. Review them before treating this draft as the shared plan.
