# Model routing

The SDK chooses a model for each turn from the models your app offers. It balances suitability, response speed, quality, and cost while keeping conversations on a stable model.

## How selection works

1. **Check eligibility.** Models must meet the turn’s capability and prompt requirements. Health information helps avoid failing models.
2. **Rank suitable models.** Reasoning needs come first. Context then determines the balance: complex chat favors competence, while calls and watch interactions put more weight on responsiveness. Language suitability also matters.
3. **Keep continuity.** A healthy, eligible model stays selected within a conversation context. A new conversation, context change, new call session, or idle reset triggers reconsideration. Reconsideration can select the same model again.

The [model catalog](model-catalog.md) supplies capabilities, assessments, and performance expectations. Recent successful attempts update speed estimates; short probes have less influence. Unknown values stay marked as unknown. Without quality, language, or speed evidence, the router preserves catalog preference order.

## Responding to delays and failures

The router supplies replacement and backup candidates. The attempt controller decides when to start them. Calls and watch interactions have shorter backup-start budgets than chat. Only the winning attempt can deliver executable tools.

Health failover is separate from ranking. A healthy conversation model stays selected even if another model gains a better speed score.

## What the app supplies

Keep one shared router across turns so it can retain health information and model choices. The app supplies:

- Available and enabled models, capability requirements, and reasoning demand.
- Interaction context, intended response language, and stable conversation, call, and turn identities.
- Attempt outcomes and refreshed remote health observations.

Select the model before preparing its model-specific prompt. Preserve turn identity through preparation, retries, and tool continuations. The app owns discovery, settings, persistence, and [inference execution](inference.md).

## Offline fallback

When the network is unavailable, the router can suggest a ready local model. The app executes that route and reports its outcome. This temporary detour preserves the saved cloud choice and its conversation affinity; pinned selections remain pinned.
