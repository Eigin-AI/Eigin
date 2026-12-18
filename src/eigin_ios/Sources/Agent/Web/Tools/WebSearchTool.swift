import Foundation

/// Native permission and display metadata for SDK web search.
struct WebSearchTool: Tool {
    static let capability = ToolCapability(
        kind: .builtIn, key: "web_search",
        displayName: Localized.Tools.Web.search,
        description: Localized.Tools.Description.webSearch,
        defaultPermissionLevel: .ask, category: .web
    )

    let name = "web_search"

    var displayName: String {
        Self.capability.displayName
    }

    var capabilities: [ToolCapability] {
        [Self.capability]
    }

    var category: ToolCapability.Category {
        .web
    }

    var defaultPermissionLevel: ToolPermissionLevel {
        .ask
    }

    func definition() -> ToolDefinition {
        ToolDefinition(
            name: name,
            description: "Search the web. Returns plain-text results.",
            parameters: JSONSchema(
                type: "object",
                properties: [
                    "query": .init(
                        type: "string",
                        description: "The search query."
                    ),
                    "focus": .init(
                        type: "string",
                        description: "Optional: Restrict results to a curated set of trusted sites for a topic.",
                        enum: ["recipes", "books", "games", "music"]
                    ),
                ],
                required: ["query"]
            )
        )
    }

    func disclosure(for toolCall: ToolCall) -> ToolDisclosure? {
        guard let args = ToolHelpers.parseArguments(toolCall.function.arguments),
              let query = (args["query"] as? String)?
              .trimmingCharacters(in: .whitespacesAndNewlines),
              !query.isEmpty
        else { return nil }
        return ToolDisclosure(
            actionPhrase: Localized.Permission.Disclosure.searchWebFor,
            detail: .inline(query)
        )
    }

    @MainActor func execute(_ toolCall: ToolCall, agent: Agent) async -> ToolResult {
        ToolResult(
            toolCallID: toolCall.id,
            content: ToolHelpers.output(errors: ["Web search requires SDK dispatch."]),
            isError: true
        )
    }
}
