# Conversations

A conversation is a sequence of turns. The host keeps the original messages and their IDs. The SDK prepares each turn, coordinates requests and tools, and splits assistant replies for display.

The Swift APIs below live under `EiginSDK.Experimental`.

## Set up

After [connecting the SDK](getting-started.md), choose a model, provide an agent identity and register the tools the host can execute. Keep a hint composer per conversation and reuse the router across turns.

## Prepare a turn

Pass the history, current facts and tool catalog to `Agent.prepare`. Use the prepared messages and selected tools in `Agent.ChatInput`. Keep the tool indices aligned with the host catalog. If preparation fails or is cancelled, stop before dispatch.

Hosts that supply their own prompts can use `Conversation.select` and `Conversation.prepare` instead. Use source indices to recover the original messages and resolve attachments.

## Run

Create an `Agent.ChatTurn` for the submission and call `run()` once. The host checks permissions and executes tools. For each request, use `Agent.requestMessages` and `Context.pageRequest` to fit the [context budget](../conversation/context-paging.md#sdk) without overwriting history.

Use `observe` for progress and [checkpoints](../conversation/agentic-loop.md#safe-checkpoints) to save interrupted work. See [turn progression](turn-progression.md) for host callbacks and cancellation.

## Name a conversation

Use `Conversation.seedTitle` for an immediate title from the first user message. Call `Conversation.generateTitle` with the original history, a background model stream and access to current title storage. Mark manual renames as `.edited` so they stay untouched.

## Display the reply

Pass the full assistant text received so far and the same message ID on each update. Call again with `isStreaming: false` when the turn ends so unfinished content can fall back to prose or code.

```swift
let blocks = EiginSDK.Experimental.Conversation.splitContentBlocks(
    text, messageID: id, isStreaming: streaming
)
```

Render blocks in order, keyed by ID. Each carries text, a kind and any metadata the renderer needs, such as a heading level, code language or image link. Display text uses LF line endings. Save the original reply.

For plain-text output, `Conversation.attributionMarkers(in:)` locates every supported attribution fence in the original message, including duplicates.
