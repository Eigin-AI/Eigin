# Turn progression

Create one turn per submission and call `run()` once. The SDK owns requests, tool sequencing, output, recovery, and continuation.

```swift
typealias Agent = Experimental.Agent

let turn = Agent.ChatTurn(
    input: input, router: router, host: host,
    presentation: presentation, observe: receive
)
let output = try await turn.run()
```

Supply initial messages, model and an optional tool registry in `input`. Reuse the router across turns. Headless consumers can omit `presentation` and `observe`.

## Register tools

Pass `nil` for `input.tools` to disable tools. Otherwise register only the tools this caller can use:

```swift
let search = try Agent.searchTool(baseURL: relayURL, apiKey: key, region: nil, compact: false)
let capability = Agent.Capability(
    key: "web_search", defaultPermission: .ask, userConfigurable: true, discovered: false
)
let registry = try Agent.Registry(tools: [
    .init(binding: search, capabilities: [capability], interactive: false)
], grants: grants)
```

Use `.host(handle:definition:)` for your own tools. For MCP, reuse one `Agent.mcpSession` per server and register selected tools from `try await session.discover()` with `.mcp(tool:)`. Supply a token callback for authenticated servers. Enable `canRetry` only if you can refresh credentials and tolerate a repeated call after a lost reply.

## Implement `Agent.TurnHost`

- In `prepare(_:inline:)`, send `context.tools` and forward inline calls to `inline.execute(_:)`.
- In `invokeHostTool(handle:call:)`, run the registered handle. Return `.completed` with the result and [screening](prompt-screening.md) details, or `.rejected` if it didn’t run.
- In `refreshTools()`, return the next registry or `nil` to remove all tools. Call `invalidate()` on the old registry when permissions or tools change.
- Use `classifyFailure` to tell the SDK which requests can recover.

Use `Agent.Grants` with `.chat` for ordinary conversations. Without approval UI, set `canPrompt: false`. Otherwise return `.once`, `.forChat`, `.deny` or `nil` (no decision) from `prompt(_:)`. Persist approved keys in `saveGrant(_:)`. A denial lasts for this submission.

## Show and save output

Use `observe` for progress, `toolStatus(_:status:)` for live tool events and `OutputEntry.toolStatus` for saved results. Use `checkpoint()` to save progress, `stop()` to finish with a checkpoint or `cancel()` to interrupt pending work.

## Browser turns

After `await initialize()`, pass a `TurnToolRegistry` and `ToolHost` to `experimentalTurn.runTurn({ provider, model, prompt, tools, host }, signal)`. Use an `AbortSignal` for cancellation. See [inference](inference.md) for credential and CORS limits.
