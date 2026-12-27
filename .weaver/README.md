# Engineering tracks

A track records an outcome Eigin has decided to pursue. Start with [Weaver](tracks/weaver/README.md), the first example. This format is a proposal for review; the prototype does not consume it yet.

## What goes where?

| Question | Authority |
| --- | --- |
| What might we do? | GitLab backlog, priorities and discussions |
| What have we agreed to achieve? | Track and milestone files on `main` |
| What has shipped into the repository? | Merged changes and their evidence |
| What should run on this Mac today? | Local working set, queue and delegation limits |
| Who is working on it elsewhere? | Ask the team or check GitLab assignments |

## Proposed format

Use Markdown with a small YAML header. Keep durable facts in one place. Read the track overview and its constraints first. Load the relevant goal, preferences and milestone for the decision at hand.

- `tracks/<track>/README.md` — the folder name is the stable track ID. `archived` is a boolean. `milestones` lists milestone IDs in reading order. Summarise the goal, definition of success and current design decisions below it.
- `tracks/<track>/intent.md` — optional when the overview is enough. Describe the problem, sub-goals and how to recognise success. Separate constraints (ask before changing) from preferences (defaults with room for judgement). Link goals to milestones. Keep implementation choices in the plan. A new milestone should serve a goal; changing the plan should not silently change the goal.
- `tracks/<track>/milestones/<id>.md` — the filename supplies the stable milestone ID. `requires` lists prerequisite milestone IDs within this track. Use `[]` for independent work. Reading order does not imply a dependency. Keep the graph acyclic.
- Use lowercase, hyphenated IDs. Keep them stable when titles or ordering change. A milestone reference is `track/milestone`, e.g. `weaver/continuity`.
- `## Outcomes` contains one GitLab-style checkbox per independently verifiable result. Check it with a short evidence reference in the MR delivering the result. A milestone is met when all its outcomes are checked on `main`. Reopen a check if a revert invalidates it. No percentage, duplicate milestone status or per-session log.
- `## Work` describes the next useful steps in ordinary language. Link backlog items where helpful. Tasks can emerge during execution; an issue is optional. Avoid stable task IDs until a real cross-reference needs them.

## How a change flows

1. Pull one or more issues into a track, or begin from an agreed idea. Merge a planning MR. No machine starts work merely because a plan merged.
2. Select the track locally. Decide what to run, when to pause and what requires approval. Other engineers can work on the same track. No shared lock or takeover protocol.
3. Deliver a coherent change with its outcome update. For example, a test proving recovery after restart can check the recovery outcome while leaving safe delivery unchecked. A second Mac sees the change when it updates its checkout. Reconcile local attempts against the new revision before continuing.
4. Add necessary refinements alongside the work. Use a Weaver-only MR for a material change in direction, a new milestone or an independent finding. Put deferred work back in GitLab. An issue link alone grants no permission to run it.
5. Archive by setting `archived: true` and recording the reason. Preserve the plan even if the team chose to stop early. Local inactivity never archives a track.

Keep private conversations, credentials, worker addresses, runtime permissions, deadlines and delivery receipts out of Git. A plan describes intent; it cannot grant an agent authority.
