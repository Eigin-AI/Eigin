# Turn preparation

`Agent.prepare` selects tools, gathers scoped hints and builds the initial messages. Supply agent identity, original history, model ID and a host tool catalog. Keep one hint composer per conversation.

```swift
typealias Agent = EiginSDK.Experimental.Agent
let prepared = try await Agent.prepare(
    model: modelID, identity: identity, history: history,
    facts: scopedFacts, catalog: toolCatalog, composer: composer, host: hintHost
)
```

Pass `prepared.messages` to `Agent.ChatInput`. Bind `prepared.tools` to the corresponding indices in the host catalog. The host owns native execution, permissions and persistence. Failed or cancelled preparation produces no dispatchable input.

For each inference round, use `Agent.requestMessages(context)` and `Context.pageRequest`. Budget the current model and tools, persist paging selections, and retain the original history. Initial hints are reused across tool continuations. Saved summaries remain readable.

## Custom preparation

Hosts supplying their own prompts can use `Conversation.select(history)` followed by `Conversation.prepare(selected, options:)`. Prepared source indices preserve native message identity. Resolve retained attachment references when building the provider request.

These APIs are experimental. Rust entry points are `TurnPreparation`, `turn_request_messages`, `page_request`, `conversation_select` and `conversation_prepare`.
