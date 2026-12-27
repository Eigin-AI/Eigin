---
requires: [direction]
---
# Reach the decision from a phone

## Outcomes

- [ ] A contributor can launch the viewer from a clean checkout, see the stage and pending question, and reach the original Pi conversation on a phone.
- [ ] A resolved question disappears. A disconnected or replaced session cannot keep showing a current claim or receive a focus request through a stale selection.

## Work

Use the [local trial](../findings.md#mobile-navigation) to refine [the attention queue](https://code.eigin.ai/dev/eigin/-/work_items/573). Replace operator-specific pane IDs with explicit local configuration. Preserve selection as attention changes. Test reconnect on the actual client, including narrow layouts, before claiming general mobile support.
