import Foundation
import SwiftData

struct GetKnowledgeTool: Tool {
    static let capability = ToolCapability(
        kind: .builtIn, key: "get_knowledge",
        displayName: Localized.Tools.Knowledge.get,
        description: Localized.Tools.Description.getKnowledge,
        defaultPermissionLevel: .always, category: .knowledge
    )

    let name = "get_knowledge"
    let knowledgeService: any KnowledgeService
    let spaceID: UUID?
    let agentID: UUID?
    /// Exposes the originating chat ID and permits reading nearby messages.
    var exposesSourceChat = true
    var isSmallContext: Bool = false
    var displayName: String {
        Self.capability.displayName
    }

    var capabilities: [ToolCapability] {
        [Self.capability]
    }

    var category: ToolCapability.Category {
        .knowledge
    }

    var defaultPermissionLevel: ToolPermissionLevel {
        .always
    }

    func definition() -> ToolDefinition {
        if isSmallContext {
            return ToolDefinition(
                name: name,
                description: "Get a knowledge entry by type and ID.",
                parameters: JSONSchema(
                    type: "object",
                    properties: [
                        "type": .init(
                            type: "string",
                            description: "Knowledge type.",
                            enum: ["actor", "thing", "fact", "output", "note"]
                        ),
                        "id": .init(type: "string", description: "Entity ID."),
                    ],
                    required: ["type", "id"]
                )
            )
        }
        var properties: [String: JSONSchema.Property] = [
            "type": .init(
                type: "string",
                description: "Knowledge type.",
                enum: ["actor", "thing", "fact", "output", "note"]
            ),
            "id": .init(
                type: "string",
                description: "Knowledge ID (e.g. \"daniel_rothmann\", \"eigin\")."
            ),
            "include_related": .init(
                type: "boolean",
                description: "If true, include full details of the top related entities (sorted by recency). Defaults to false."
            ),
            "related_limit": .init(
                type: "integer",
                description: "Maximum related entities to expand when include_related is true. Defaults to 5."
            ),
        ]
        var description = "Get full details for a single piece of knowledge by type and ID. Always returns all fields and the complete relationship ID lists. Optionally include expanded details of the top related entities."
        if exposesSourceChat {
            description += " You can also include nearby messages from the source chat."
            properties.merge([
                "include_context": .init(
                    type: "boolean",
                    description: "If true and this entry was created in a chat, include surrounding messages from that chat. Defaults to false."
                ),
                "context_characters": .init(
                    type: "integer",
                    description: "Total characters of surrounding chat context to include. Split evenly before/after the entry. Defaults to 2000."
                ),
            ], uniquingKeysWith: { _, new in new })
        }
        return ToolDefinition(
            name: name, description: description,
            parameters: JSONSchema(type: "object", properties: properties, required: ["type", "id"])
        )
    }

    @MainActor func execute(_ toolCall: ToolCall, agent: Agent) async -> ToolResult {
        let callID = toolCall.id

        guard let args = ToolHelpers.parseArguments(toolCall.function.arguments) else {
            return ToolResult(
                toolCallID: callID,
                content: ToolHelpers.output(errors: ["Invalid JSON arguments"]),
                isError: true
            )
        }
        guard let entityType = args["type"] as? String else {
            return ToolResult(
                toolCallID: callID,
                content: ToolHelpers.output(errors: ["Missing 'type' parameter"]),
                isError: true
            )
        }
        guard var entityID = args["id"] as? String else {
            return ToolResult(
                toolCallID: callID,
                content: ToolHelpers.output(errors: ["Missing 'id' parameter"]),
                isError: true
            )
        }
        // Strip type prefix if included (e.g. "actor.daniel" → "daniel").
        if entityID.hasPrefix("\(entityType).") {
            entityID = String(entityID.dropFirst(entityType.count + 1))
        }

        let includeRelated = (args["include_related"] as? Bool) ?? false
        let relatedLimit = (args["related_limit"] as? Int) ?? 5
        let includeContext = (args["include_context"] as? Bool) ?? false
        let contextCharacters = (args["context_characters"] as? Int) ?? 2000

        do {
            guard let entity = try await knowledgeService.getEntity(
                type: entityType,
                id: entityID,
                spaceID: spaceID,
                agentID: agentID
            ) else {
                return ToolResult(
                    toolCallID: callID,
                    content: ToolHelpers
                        .output(errors: ["Knowledge entry '\(entityType).\(entityID)' not found"]),
                    isError: true
                )
            }

            // Direct recall — the strongest use signal.
            await knowledgeService.recordAccess(
                type: entityType,
                id: entityID,
                spaceID: spaceID,
                agentID: agentID
            )

            var result = await formatKnowledgeEntityWithRelations(
                entity,
                knowledgeService: knowledgeService,
                spaceID: spaceID,
                agentID: agentID,
                includeRelatedDetail: includeRelated,
                relatedLimit: relatedLimit
            )

            let source = try await sourceContext(
                type: entityType,
                id: entityID,
                agent: agent,
                budget: includeContext ? contextCharacters : nil
            )
            for (key, value) in source {
                result[key] = value
            }

            return ToolResult(
                toolCallID: callID,
                content: ToolHelpers.output(result: result),
                isError: false
            )
        } catch {
            return ToolResult(
                toolCallID: callID,
                content: ToolHelpers.output(errors: [error.localizedDescription]),
                isError: true
            )
        }
    }

    // MARK: - Chat context expansion

    @MainActor private func sourceContext(
        type: String,
        id: String,
        agent: Agent,
        budget: Int?
    ) async throws -> [String: String] {
        guard exposesSourceChat,
              let source = try await knowledgeService.getFirmSource(
                  type: type,
                  id: id,
                  spaceID: spaceID,
                  agentID: agentID
              ),
              let chatID = source.chatID
        else { return [:] }
        var result = ["chat_id": chatID.uuidString]
        if let budget {
            result["surrounding_context"] = fetchSurroundingContext(
                chatID: chatID,
                anchor: source.createdAt,
                agent: agent,
                budget: budget
            )
        }
        return result
    }

    /// Fetch messages surrounding the entry's creation timestamp, within a character budget.
    @MainActor private func fetchSurroundingContext(
        chatID: UUID, anchor: Date, agent: Agent, budget: Int
    ) -> String? {
        guard let context = agent.modelContext else { return nil }
        // Verify the chat exists and belongs to this agent.
        var chatDescriptor = FetchDescriptor<Chat>(
            predicate: #Predicate { $0.id == chatID }
        )
        chatDescriptor.fetchLimit = 1

        guard let chat = (try? context.fetch(chatDescriptor))?.first,
              chat.agentID == agent.id
        else {
            return nil
        }

        // Fetch user/assistant messages sorted by timestamp ascending.
        let fetchChatID = chatID
        let messageDescriptor = FetchDescriptor<Message>(
            predicate: #Predicate { message in
                message.chat?.id == fetchChatID
                    && (message.role == "user" || message.role == "assistant")
            },
            sortBy: [SortDescriptor(\.timestamp, order: .forward)]
        )

        guard let messages = try? context.fetch(messageDescriptor), !messages.isEmpty else {
            return nil
        }

        // Find the message closest to the anchor timestamp.
        let anchorIndex = messages.enumerated().min(by: {
            abs($0.element.timestamp.timeIntervalSince(anchor))
                < abs($1.element.timestamp.timeIntervalSince(anchor))
        })!.offset

        let halfBudget = budget / 2

        let before = contextLines(messages[..<anchorIndex].reversed(), budget: halfBudget)
        let after = contextLines(messages[anchorIndex...], budget: halfBudget)
        let allLines = Array(before.reversed()) + after
        guard !allLines.isEmpty else { return nil }
        return allLines.joined(separator: "\n\n")
    }

    @MainActor private func contextLines(
        _ messages: some Sequence<Message>,
        budget: Int
    ) -> [String] {
        var lines: [String] = []
        var used = 0
        for message in messages {
            let line = formatContextMessage(message)
            if used + line.count > budget { break }
            lines.append(line)
            used += line.count
        }
        return lines
    }

    private func formatContextMessage(_ message: Message) -> String {
        let cleaned = ChatTags.stripAll(from: message.content)
        let speaker = message.role == "user" ? "User" : "Assistant"
        return "\(speaker): \(cleaned)"
    }
}
