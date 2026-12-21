# System hints

`SystemHintComposer` selects and renders per-turn context from host facts. It returns an immutable `SystemHint`; conversation preparation inserts it into the outgoing request without changing stored messages or the stable system prompt.

The API is experimental: Apple uses `EiginSDK.Experimental.SystemHints`; browsers use `@eigin/sdk`.

## Inputs

Keep one composer per conversation. Use the default full/small profiles or supply ordered built-in section lists. State is shared across profiles and resets when access scope changes.

Each turn contains four groups:

- `conversation`: agent/space scope, chat ID, selected messages, space instructions, and interaction facts.
- `runtime`: evaluation time, profile, BCP-47 locale, environment, and model facts.
- `agent`: connected skill/flow, intent, and guidance contexts.
- `sources`: availability of knowledge and initiative reads.

Missing optional domains mean disconnected; present empty values mean connected with no records. Source flags never grant authorization.

Messages use `HintMessageRole`. Convert existing strings with `systemHintMessageRole` (`SystemHints.messageRole` on Apple); custom roles retain their exact value in `Other`.

The SDK handles segmentation and localized lists with ICU4X. Runtime locale controls list formatting, independently of response language. Invalid locale syntax fails before state changes; unsupported locales use ICU fallback. Hosts supply local calendar and recurrence facts.

## Host reads and effects

```text
read(scope, DataRequest) -> DataResult
perform(scope, Effect) -> EffectResult
```

Reads supply authorized snapshots, embeddings, skill-search results, guidance history, and access validation. They may refresh caches. Durable changes use effects.

`RecordGuidance` compares the expected history entry and records the selected delivery. The SDK awaits acceptance before including guidance, retrying contention at most three times. Failed persistence omits guidance. Hosts without guidance persistence can omit the effect implementation.

## Inserting hints

Keep hints typed until conversation preparation:

```swift
let hint = try await composer.compose(turn, host: host)
let options = EiginSDK.Experimental.Conversation.Options(
    systemPrompt: systemPrompt, systemHint: hint, supportsVision: supportsVision
)
let messages = EiginSDK.Experimental.Conversation.prepare(selected, options: options)
```

Continuation/paging callers construct `Conversation.Hint(sections: [instruction])` and call `appendHint`. Browsers call `initialize()` first, then use `SystemHint`, `conversationPrepare`, or `conversationAppendHint`.

Supply untagged sections; the value owns `<system_hint>` tags. Empty hints add no messages. `render()` is for inspection; do not rewrap its output. Appending preserves attachments and provenance. With no user message, it creates a request-only user message.

## Authorization and lifecycle

- Hosts authorize data. `AuthorizedKnowledgeSnapshot` carries the full authorized workspace, consistent metadata, scope identity, and access revision. Workspace methods provide no authorization themselves.
- Use `knowledgeSnapshotScopeKey` (`Knowledge.snapshotScopeKey` on Apple). Change the access revision when authorized sources or expiry state change, and validate it against current access when requested.
- Initiative preparations have independent authorization, including turns without user text or a related-knowledge section. Failed validation removes findings while preserving valid task/history context.
- Optional unavailable data is omitted. Unverifiable knowledge is withheld; confirmed revocation clears retained content.
- Operations are single-use. Overlap on one composer returns `Busy`; cancellation rejects late results and returns no successful partial hint.
- Cancellation and inference failure leave completed effects and already-applied section state intact.
- The SDK preserves supplied instruction text. Applications own escaping, PII handling, and prompt-security policy.

## Skill retrieval

Pass eligible skills, query parts and optional tagged vectors to `Skills.rank` on Apple or `rankSkills` in the browser. Forward the result unchanged: only `Unavailable` triggers the catalog fallback.
