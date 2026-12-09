import EiginSDK
import Foundation

/// The result of executing a single tool call.
struct ToolResult {
    /// Stable text identifying interrupted results in persisted conversation history.
    static let interruptedContent = "Tool execution was interrupted. Completion is unknown; do not repeat the action without checking its state."

    let toolCallID: String
    let content: String
    let isError: Bool
    var screeningPolicy: EiginSDK.Experimental.Agent.ResultPolicy?
    /// Per-result error-array origin; overrides the tool’s declaration.
    var errorOrigin: EiginSDK.Experimental.Agent.PartOrigin?
}

/// Distinguishes a tool's own result from a synthetic return before completion.
enum ToolDispatchResult {
    case completed(ToolResult)
    case rejected(ToolResult)

    var result: ToolResult {
        switch self {
        case .completed(let result), .rejected(let result): result
        }
    }
}

/// Executes tool calls against an Agent model.
protocol ToolExecutor: Sendable {
    @MainActor func dispatch(_ toolCall: ToolCall, agent: Agent) async -> ToolDispatchResult
    /// Returns the execution mode for a tool by name. Defaults to `.background`.
    func executionMode(for toolName: String) -> ToolExecutionMode
    /// Disclosure for a tool call, for the permission sheet. Defaults to `nil`.
    func disclosure(for toolCall: ToolCall) -> ToolDisclosure?
}

extension ToolExecutor {
    @MainActor func execute(_ toolCall: ToolCall, agent: Agent) async -> ToolResult {
        await dispatch(toolCall, agent: agent).result
    }

    func executionMode(for toolName: String) -> ToolExecutionMode {
        .background
    }

    func disclosure(for toolCall: ToolCall) -> ToolDisclosure? {
        nil
    }
}
