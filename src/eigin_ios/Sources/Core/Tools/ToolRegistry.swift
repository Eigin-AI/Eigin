import Foundation

/// Collects tools and dispatches calls by name lookup.
struct ToolRegistry: ToolExecutor {
    private let toolsByName: [String: any Tool]
    let isSmallContext: Bool

    private let coordinatesKnowledge: Bool

    init(tools: [any Tool], isSmallContext: Bool = false, coordinatesKnowledge: Bool = false) {
        self.coordinatesKnowledge = coordinatesKnowledge
        var map = [String: any Tool]()
        for tool in tools {
            map[tool.name] = tool
        }
        toolsByName = map
        self.isSmallContext = isSmallContext
    }

    /// Tool definitions for passing to the chat service.
    var definitions: [ToolDefinition] {
        toolsByName.values
            .map { $0.definition() }
            .sorted(by: { (a: ToolDefinition, b: ToolDefinition) in
                a.function.name < b.function.name
            })
    }

    /// Maximum characters for tool result content in small-context mode.
    private static let smallContextResultLimit = 2000

    func executionMode(for toolName: String) -> ToolExecutionMode {
        toolsByName[toolName]?.executionMode ?? .background
    }

    func disclosure(for toolCall: ToolCall) -> ToolDisclosure? {
        toolsByName[toolCall.function.name]?.disclosure(for: toolCall)
    }

    @MainActor func dispatch(_ toolCall: ToolCall, agent: Agent) async -> ToolDispatchResult {
        guard let tool = toolsByName[toolCall.function.name] else {
            AppLogger.warning(
                "Unknown tool \(public: toolCall.function.name); registered: \(private: toolsByName.keys.sorted().joined(separator: ", "))",
                category: .tool
            )
            return .rejected(.init(
                toolCallID: toolCall.id,
                content: ToolHelpers.output(errors: ["Unknown tool: \(toolCall.function.name)"]),
                isError: true
            ))
        }
        var result: ToolResult
        if coordinatesKnowledge, tool.category == .knowledge {
            do {
                result = try await KnowledgeOperationCoordinator.shared.perform {
                    await tool.execute(toolCall, agent: agent)
                }
            } catch {
                return .rejected(.init(
                    toolCallID: toolCall.id,
                    content: error.localizedDescription,
                    isError: true
                ))
            }
        } else {
            result = await tool.execute(toolCall, agent: agent)
        }
        if isSmallContext, !result.isError,
           result.content.count > Self.smallContextResultLimit
        {
            result = ToolResult(
                toolCallID: result.toolCallID,
                content: String(result.content.prefix(Self.smallContextResultLimit)),
                isError: false
            )
        }
        var policy = result.screeningPolicy ?? tool.screeningPolicy(for: toolCall)
        if let origin = result.errorOrigin {
            if policy == nil { policy = .init(fields: [], errorOrigin: origin) }
            policy?.errorOrigin = origin
        }
        result.screeningPolicy = policy
        return .completed(result)
    }

    /// Dynamic display names registered at runtime (e.g. MCP tools).
    @MainActor static var dynamicDisplayNames: [String: String] = [:]

    /// Display name for a tool, looked up from all known tool types.
    /// Falls back to dynamic names for MCP tools not in the static metadata.
    static func displayName(for toolName: String) -> String {
        if let name = allDisplayNames[toolName] { return name }
        if let name = MainActor.assumeIsolated({ dynamicDisplayNames[toolName] }) { return name }
        return deriveMCPDisplayName(toolName) ?? toolName
    }

    /// Capabilities for a tool, looked up from all known tool types.
    /// MCP tools (prefixed with "mcp__") return a discovered capability keyed by their full name.
    static func capabilities(for toolName: String) -> [ToolCapability] {
        if let meta = allToolMetadata[toolName] { return meta.capabilities }
        if toolName.hasPrefix("mcp__") {
            let display = MainActor.assumeIsolated { dynamicDisplayNames[toolName] }
                ?? deriveMCPDisplayName(toolName)
                ?? toolName
            return [ToolCapability(
                kind: .discovered, key: toolName,
                displayName: display,
                defaultPermissionLevel: MCPToolProxy.defaultCapability.defaultPermissionLevel,
                category: .extensions
            )]
        }
        return []
    }

    /// One-sentence description of what a tool does, for the sheet a person
    /// reviews a call in. MCP tools discovered at runtime have none.
    static func description(for toolName: String) -> String? {
        allToolMetadata[toolName]?.description
    }

    /// Derives a display name from an MCP tool ID: "mcp__server_name__tool" → "Server Name: Tool"
    private static func deriveMCPDisplayName(_ toolName: String) -> String? {
        guard toolName.hasPrefix("mcp__") else { return nil }
        let remainder = String(toolName.dropFirst(5))
        guard let range = remainder.range(of: "__") else { return nil }
        let server = String(remainder[..<range.lowerBound]).titleCased
        let tool = String(remainder[range.upperBound...]).titleCased
        return "\(server): \(tool)"
    }

    // MARK: - Capability Registry

    /// All built-in capabilities, collected from domain tool kits.
    /// Adding a new tool? Add it to the appropriate domain ToolKit.
    static let allBuiltInCapabilities: [ToolCapability] =
        allKitCapabilities + [MCPToolProxy.defaultCapability]

    /// Look up a capability by key (for Codable restoration, permissions UI).
    static func capability(forKey key: String) -> ToolCapability? {
        allBuiltInCapabilities.first { $0.key == key }
    }

    /// Built-in capabilities grouped by category (for permissions UI).
    /// Non-user-configurable machinery (done, background notify, skill flows)
    /// is excluded — it has no permission decision for the user to make.
    static func capabilities(for category: ToolCapability.Category) -> [ToolCapability] {
        allBuiltInCapabilities.filter { $0.category == category && $0.isUserConfigurable }
    }

    // MARK: - Static Metadata

    private static let allDisplayNames: [String: String] = allToolMetadata.mapValues(\.displayName)

    static let allToolMetadata: [String: ToolMetadata] = {
        var map = [String: ToolMetadata]()
        for cap in allKitCapabilities {
            map[cap.key] = ToolMetadata(
                displayName: cap.displayName, description: cap.description,
                capabilities: [cap]
            )
        }
        for kit in allKits {
            for (name, cap) in kit.capabilityAliases {
                map[name] = ToolMetadata(
                    displayName: cap.displayName, description: cap.description,
                    capabilities: [cap]
                )
            }
        }
        return map
    }()

    struct ToolMetadata {
        let displayName: String
        let description: String?
        let capabilities: [ToolCapability]
    }
}
