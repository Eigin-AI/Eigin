@testable import Eigin
import Foundation
import SwiftData
import Testing

@Suite("ChatMigration", .serialized)
struct ChatMigrationTests {
    // MARK: - Helpers

    @MainActor
    private func makeContainer() throws -> ModelContainer {
        let config = ModelConfiguration(isStoredInMemoryOnly: true)
        return try ModelContainer(
            for: Schema(SchemaV14.models, version: SchemaV14.versionIdentifier),
            configurations: config
        )
    }

    @MainActor
    private func makeChat(in container: ModelContainer, spaceID: UUID? = nil) -> Chat {
        let chat = Chat(agentID: UUID())
        chat.spaceID = spaceID
        container.mainContext.insert(chat)
        return chat
    }

    @MainActor
    private func makeKnowledgeSource(
        in container: ModelContainer,
        chatID: UUID,
        spaceID: UUID? = nil
    ) -> FirmSource {
        let source = FirmSource(
            path: "knowledge/note/test.firm",
            content: "note test { content = \"test\" }",
            spaceID: spaceID,
            chatID: chatID
        )
        container.mainContext.insert(source)
        return source
    }

    @MainActor private func makePublicSpace(for chat: Chat, in container: ModelContainer) -> UUID {
        let space = Space(agentID: chat.agentID)
        container.mainContext.insert(space)
        return space.id
    }

    @Test @MainActor func malformedMoveNeverRemovesTheCurrentSpace() async throws {
        let container = try makeContainer()
        let agent = Agent(name: "Test", providerID: UUID(), model: "test")
        let chat = Chat(agentID: agent.id)
        let space = Space(agentID: agent.id)
        chat.spaceID = space.id
        container.mainContext.insert(agent)
        container.mainContext.insert(chat)
        container.mainContext.insert(space)
        try container.mainContext.save()
        let tool = MoveChatToSpaceTool(chatID: chat.id)
        for arguments in ["{", #"{"space_id":42}"#, #"{"space_id":"invalid"}"#] {
            let call = ToolCall(
                id: "move",
                type: "function",
                function: .init(name: tool.name, arguments: arguments)
            )
            let result = await tool.execute(call, agent: agent)
            #expect(result.isError)
            #expect(chat.spaceID == space.id)
        }
    }

    @Test @MainActor func privateMoveRequiresUserAndPreservesIntentScope() throws {
        let container = try makeContainer()
        let context = container.mainContext
        let chat = makeChat(in: container)
        let space = Space(agentID: chat.agentID)
        space.isPrivate = true
        context.insert(space)
        let intent = Intent(agentID: chat.agentID, content: "Plan", chatID: chat.id)
        context.insert(intent)
        let source = makeKnowledgeSource(in: container, chatID: chat.id)
        try ChatMigration.moveChat(chat, toSpaceID: space.id, context: context)
        #expect(throws: ChatMigration.MoveError.self) {
            try ChatMigration.moveChat(chat, toSpaceID: nil, context: context)
        }
        let stored = try ModelContext(container).fetch(FetchDescriptor<Intent>())
        #expect(stored.first?.spaceID == space.id)
        #expect(source.spaceID == space.id)
        try ChatMigration.moveChat(chat, toSpaceID: nil, context: context, userInitiated: true)
        #expect(intent.spaceID == nil)
        #expect(source.spaceID == nil)
    }

    @Test @MainActor func moveChatUpdatesSpaceID() throws {
        let container = try makeContainer()
        let chat = makeChat(in: container)
        let spaceA = makePublicSpace(for: chat, in: container)
        chat.spaceID = spaceA

        let spaceB = makePublicSpace(for: chat, in: container)
        try ChatMigration.moveChat(chat, toSpaceID: spaceB, context: container.mainContext)

        #expect(chat.spaceID == spaceB)
    }

    @Test @MainActor func moveChatMigratesKnowledgeSources() throws {
        let container = try makeContainer()
        let chat = makeChat(in: container)
        let spaceA = makePublicSpace(for: chat, in: container)
        chat.spaceID = spaceA
        let source = makeKnowledgeSource(in: container, chatID: chat.id, spaceID: spaceA)

        let spaceB = makePublicSpace(for: chat, in: container)
        try ChatMigration.moveChat(chat, toSpaceID: spaceB, context: container.mainContext)

        #expect(source.spaceID == spaceB)
    }

    @Test @MainActor func unrelatedDataUnaffected() throws {
        let container = try makeContainer()
        let chat = makeChat(in: container)
        let spaceA = makePublicSpace(for: chat, in: container)
        chat.spaceID = spaceA
        let otherChatID = UUID()

        // Knowledge source from a different chat
        let otherSource = makeKnowledgeSource(in: container, chatID: otherChatID, spaceID: spaceA)

        let spaceB = makePublicSpace(for: chat, in: container)
        try ChatMigration.moveChat(chat, toSpaceID: spaceB, context: container.mainContext)

        #expect(otherSource.spaceID == spaceA)
    }

    @Test @MainActor func removeFromSpaceSetsNil() throws {
        let container = try makeContainer()
        let chat = makeChat(in: container)
        let spaceA = makePublicSpace(for: chat, in: container)
        chat.spaceID = spaceA
        let source = makeKnowledgeSource(in: container, chatID: chat.id, spaceID: spaceA)

        try ChatMigration.moveChat(chat, toSpaceID: nil, context: container.mainContext)

        #expect(chat.spaceID == nil)
        #expect(source.spaceID == nil)
    }
}
