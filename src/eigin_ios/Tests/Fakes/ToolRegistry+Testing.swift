@testable import Eigin
import Testing

extension ToolRegistry {
    /// Exercises individual native implementations outside an SDK submission.
    @MainActor func execute(_ call: ToolCall, agent: Agent) async -> ToolResult {
        guard let tool = tools.first(where: { $0.name == call.function.name }) else {
            Issue.record("Missing native test registration: \(call.function.name)")
            return .init(toolCallID: call.id, content: "", isError: true)
        }
        return await invoke(tool, call: call, agent: agent).result
    }
}
