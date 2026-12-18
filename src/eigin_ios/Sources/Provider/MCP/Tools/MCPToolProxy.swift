import EiginSDK
import Foundation

/// Native permission and display metadata for an SDK-owned MCP binding.
struct MCPToolProxy: Tool {
    static let defaultCapability = ToolCapability(
        kind: .builtIn, key: "mcp_server",
        displayName: Localized.Ui.useMcpServers,
        defaultPermissionLevel: .ask, category: .extensions
    )

    let remoteTool: EiginSDK.Experimental.Agent.RemoteTool
    let name: String
    let displayName: String

    init(remoteTool: EiginSDK.Experimental.Agent.RemoteTool, serverName: String) {
        self.remoteTool = remoteTool
        name = remoteTool.definition().name
        let label = remoteTool.title() ?? remoteTool.remoteName().titleCased
        displayName = "\(serverName): \(label)"
    }

    var capabilities: [ToolCapability] {
        [ToolCapability(
            kind: .discovered, key: name, displayName: displayName,
            defaultPermissionLevel: Self.defaultCapability.defaultPermissionLevel,
            category: .extensions
        )]
    }

    var category: ToolCapability.Category {
        .extensions
    }

    var defaultPermissionLevel: ToolPermissionLevel {
        .ask
    }

    func definition() -> ToolDefinition {
        let definition = remoteTool.definition()
        let parameters = try? JSONDecoder().decode(
            JSONSchema.self, from: Data(definition.parametersJson.utf8)
        )
        return ToolDefinition(
            name: name, description: definition.description,
            parameters: parameters ?? JSONSchema(type: "object")
        )
    }

    /// Only the SDK registry may invoke a remote binding.
    @MainActor func execute(_ toolCall: ToolCall, agent: Agent) async -> ToolResult {
        ToolResult(
            toolCallID: toolCall.id,
            content: ToolHelpers.output(errors: ["MCP tool requires SDK dispatch."]),
            isError: true
        )
    }
}
