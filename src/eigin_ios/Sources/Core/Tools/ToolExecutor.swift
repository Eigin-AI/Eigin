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
