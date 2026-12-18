public extension EiginSDK.Experimental.Agent {
    /// Platform capabilities used by a complete turn.
    protocol TurnHost: Sendable {
        /// Prepares platform request capabilities from SDK-owned context.
        func prepare(_ context: ChatContext, inline: InlineTools) async throws -> PreparedRequest
        /// Invokes the host tool selected by the turn tool registry.
        func invokeHostTool(handle: String, call: EiginSDK.Experimental.Inference.ToolCall) async -> ToolExecution
        /// Requests approval. Return nil when no decision was made.
        func prompt(_ call: EiginSDK.Experimental.Inference.ToolCall) async -> Grant?
        /// Persists an approved chat grant for the supplied capability keys.
        func saveGrant(_ keys: [String]) async
        /// Reports progress for host, SDK and MCP tools.
        func toolStatus(_ call: EiginSDK.Experimental.Inference.ToolCall, status: Status) async
        /// Supplies a replacement snapshot, or nil to withdraw all tools.
        func refreshTools() async -> Registry?
        /// Reports explicit application completion independently of cancellation.
        func completionRequested() async -> Bool
        /// Classifies a request failure for turn recovery.
        func classifyFailure(_ error: EiginSDK.Experimental.Inference.RequestFailure) -> TurnFailure
    }

    /// Distinguishes completed dispatches from host rejections that bypass assessment.
    enum ToolExecution: Sendable {
        case completed(RegisteredResult)
        case rejected(EiginSDK.Experimental.Inference.LocalToolResult)
    }

    /// Presentation work the turn waits for before continuing.
    protocol TurnPresentation: Sendable {
        /// Ends the prose segment and prepares presentation for a cloud tool batch.
        func finishToolProse(hasProse: Bool) async
        /// Completes presentation handoff before tool execution.
        func beforeTool(_ call: EiginSDK.Experimental.Inference.ToolCall) async
        /// Restores presentation before admitting the completed result.
        func afterTool() async
        /// Finishes displayed output before completion or recovery.
        func drain() async
    }
}

public extension EiginSDK.Experimental.Agent.TurnHost {
    func prompt(_: EiginSDK.Experimental.Inference.ToolCall) async -> EiginSDK.Experimental.Agent.Grant? {
        nil
    }

    func saveGrant(_: [String]) async {}

    func toolStatus(_: EiginSDK.Experimental.Inference.ToolCall, status _: EiginSDK.Experimental.Agent.Status) async {}

    func completionRequested() async -> Bool {
        false
    }
}

public extension EiginSDK.Experimental.Agent.TurnPresentation {
    func finishToolProse(hasProse _: Bool) async {}
    func beforeTool(_: EiginSDK.Experimental.Inference.ToolCall) async {}
    func afterTool() async {}
    func drain() async {}
}
