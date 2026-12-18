#if DEBUG || EIGIN_DEV
import Foundation

/// Records calls made through explicit native test registrations.
@MainActor
final class FakeToolExecutor {
    private(set) var calls: [ToolCall] = []
    private var results: [String: ToolResult] = [:]
    var onExecute: (() -> Void)?

    func registry(_ names: [String] = ["read_core"]) -> ToolRegistry {
        ToolRegistry(tools: names.map { RegisteredTool(name: $0, recorder: self) })
    }

    func setResult(for toolCallID: String, content: String, isError: Bool = false) {
        results[toolCallID] = ToolResult(toolCallID: toolCallID, content: content, isError: isError)
    }

    private struct RegisteredTool: Tool {
        let name: String
        let recorder: FakeToolExecutor
        var displayName: String {
            name
        }

        var capabilities: [ToolCapability] {
            [.init(
                kind: .builtIn,
                key: name,
                displayName: name,
                defaultPermissionLevel: .always,
                category: .agent
            )]
        }

        func definition() -> ToolDefinition {
            .init(name: name, description: name, parameters: .init(type: "object"))
        }

        @MainActor func execute(_ call: ToolCall, agent: Agent) async -> ToolResult {
            recorder.calls.append(call)
            recorder.onExecute?()
            return recorder.results[call.id] ?? .init(
                toolCallID: call.id, content: "{\"result\":\"OK\"}", isError: false
            )
        }
    }
}
#endif
