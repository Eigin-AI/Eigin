import EiginSDK
import Foundation

/// Keeps the SDK snapshot and its opaque native handles together across refreshes.
@MainActor
struct TurnTools {
    typealias SDK = EiginSDK.Experimental.Agent
    let registry: SDK.Registry
    let selection: ToolRegistry
    private let native: [String: any Tool]

    init(_ selection: ToolRegistry, policy: any ToolPermissionPolicy, hasUI: Bool) throws {
        var grants = policy.grants
        grants.canPrompt = hasUI && grants.canPrompt
        var native: [String: any Tool] = [:]
        var registrations: [SDK.Registration] = []
        for tool in selection.tools {
            let binding: SDK.Binding
            switch tool {
            case is WebSearchTool:
                guard let search = Self.searchBinding(compact: selection.isSmallContext)
                else { continue }
                binding = search
            case let proxy as MCPToolProxy:
                binding = .mcp(tool: proxy.remoteTool)
            default:
                let handle = UUID().uuidString
                native[handle] = tool
                binding = try .host(
                    handle: handle,
                    definition: InferenceSDKConversion.tool(tool.definition())
                )
            }
            registrations.append(.init(
                binding: binding, capabilities: tool.capabilities.map(\.sdkCapability),
                interactive: tool.executionMode == .interactive
            ))
        }
        registry = try SDK.Registry(tools: registrations, grants: grants)
        self.selection = selection
        self.native = native
    }

    /// Rebuild skill bindings with the same space access and UI handlers as the initial request.
    static func refresh(
        context: ToolContext, session: SkillSession, agent: Agent, compact: Bool
    ) -> ChatTurnHost.ToolRefresh {
        {
            await session.prepareActiveSkills(agent: agent)
            return ToolRegistry.chatCatalog(
                context: context, compact: compact, permissionPolicy: session.permissionPolicy,
                mcpSkills: session.mcpSkills(context: agent.modelContext)
            ).registry(small: compact)
        }
    }

    /// An unconfigured relay must not disable unrelated tools.
    private static func searchBinding(compact: Bool) -> SDK.Binding? {
        guard let url = RelayConfiguration.baseURL,
              let key = RelayConfiguration.apiKey else { return nil }
        return try? SDK.searchTool(
            baseURL: url, apiKey: key, region: Locale.current.region?.identifier, compact: compact
        )
    }

    func nativeTool(handle: String) -> (any Tool)? {
        native[handle]
    }

    func permissionRequest(for call: ToolCall) -> PermissionRequest {
        let name = call.function.name
        let tool = selection.tools.first { $0.name == name }
        return PermissionRequest(
            id: UUID().uuidString, toolName: name,
            toolDisplayName: tool?.displayName ?? ToolRegistry.displayName(for: name),
            disclosure: tool?.disclosure(for: call)
        )
    }

    func currentCapabilities(for keys: [String]) -> [ToolCapability]? {
        for case let proxy as MCPToolProxy in selection.tools where keys.contains(proxy.name) {
            guard proxy.remoteTool.isCurrent() else { return nil }
        }
        let capabilities = selection.tools.flatMap(\.capabilities)
        let matches = keys.compactMap { key in capabilities.first { $0.key == key } }
        return matches.count == keys.count ? matches : nil
    }
}
