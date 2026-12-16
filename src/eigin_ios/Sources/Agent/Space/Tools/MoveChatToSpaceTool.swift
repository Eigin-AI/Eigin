import Foundation
import SwiftData

struct MoveChatToSpaceTool: Tool {
    static let capability = ToolCapability(
        kind: .builtIn, key: "move_chat_to_space",
        displayName: Localized.Tools.Space.moveChat,
        description: Localized.Tools.Description.moveChatToSpace,
        defaultPermissionLevel: .ask, category: .chats
    )

    let name = "move_chat_to_space"
    var isSmallContext: Bool = false
    let chatID: UUID?
    var displayName: String {
        Self.capability.displayName
    }

    var capabilities: [ToolCapability] {
        [Self.capability]
    }

    var category: ToolCapability.Category {
        .chats
    }

    var defaultPermissionLevel: ToolPermissionLevel {
        .ask
    }

    init(chatID: UUID? = nil) {
        self.chatID = chatID
    }

    func definition() -> ToolDefinition {
        ToolDefinition(
            name: name,
            description: "Move the current chat into a space, or remove it from its current space.",
            parameters: JSONSchema(
                type: "object",
                properties: [
                    "space_id": .init(
                        type: "string",
                        description: "The UUID of the target space. Omit or pass null to remove the chat from its current space."
                    ),
                ]
            )
        )
    }

    @MainActor func execute(_ toolCall: ToolCall, agent: Agent) async -> ToolResult {
        let id = toolCall.id

        guard let context = agent.modelContext else {
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(errors: ["No model context available"]),
                isError: true
            )
        }

        guard let chatID else {
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(errors: ["No active chat"]),
                isError: true
            )
        }

        guard let chat = ChatLookup.find(chatID, in: context),
              chat.agentID == agent.id
        else {
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(errors: ["Chat not found"]),
                isError: true
            )
        }

        let denied = ToolResult(toolCallID: id, content: ToolHelpers.output(errors: [
            "Cannot move this chat. Private chats require a user move. Active initiatives must stay in their original space.",
        ]), isError: true)

        guard let args = ToolHelpers.parseArguments(toolCall.function.arguments)
        else { return denied }
        let destination: Space?
        if let value = args["space_id"], !(value is NSNull) {
            guard let text = value as? String,
                  let id = UUID(uuidString: text) else { return denied }
            let descriptor = FetchDescriptor<Space>(predicate: #Predicate { $0.id == id })
            guard let space = try? context.fetch(descriptor).first,
                  space.agentID == agent.id else { return denied }
            destination = space
        } else {
            destination = nil
        }
        do { try ChatMigration.moveChat(chat, toSpaceID: destination?.id, context: context) }
        catch { return denied }

        guard let space = destination else {
            return ToolResult(toolCallID: id, content: ToolHelpers.output(result: [
                "status": "OK",
                "message": "Chat removed from space. Data from this chat was migrated.",
            ]), isError: false)
        }
        var note = "Data from this chat was migrated."
        if space.isPrivate {
            note += " This is a private space. Its existing data will not be available until your next turn — if you need to access it, end your turn and it will become available when the user sends their next message."
        }

        return ToolResult(toolCallID: id, content: ToolHelpers.output(result: [
            "status": "OK",
            "space_name": space.name,
            "note": note,
        ]), isError: false)
    }
}
