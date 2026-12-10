@testable import Eigin
import Foundation
import SwiftData
import Testing

@Suite("Live call return", .serialized) @MainActor
struct LiveCallReturnTests {
    @Test(
        "Call dismissal reloads the latest page and preserves its error",
        arguments: [false, true]
    )
    func reloadsLatestContent(failed: Bool) async throws {
        let config = ModelConfiguration(isStoredInMemoryOnly: true)
        let container = try ModelContainer(
            for: Schema(SchemaV16.models, version: SchemaV16.versionIdentifier),
            configurations: config
        )
        let chat = Chat(agentID: UUID(), spaceID: nil)
        container.mainContext.insert(chat)
        for index in 0 ..< 50 {
            let message = Message(role: "user", content: "Message \(index)")
            message.timestamp = Date(timeIntervalSince1970: Double(index))
            message.chat = chat
            container.mainContext.insert(message)
        }
        try container.mainContext.save()
        let viewModel = ChatViewModel(chatID: chat.id)
        viewModel.setUp(modelContext: container.mainContext)
        await viewModel.preloadAllMessages().value
        viewModel.window.messages = Array(viewModel.window.allPersisted.prefix(10))
            .map { $0.toChatMessage() }
        viewModel.window.windowStartIndex = 0
        if failed { viewModel.setLiveCallError(LiveCallStartupError.microphonePermissionDenied) }

        viewModel.syncLiveCallMessages()

        #expect(!viewModel.window.hasNewerMessages)
        #expect(viewModel.window.messages.last?.content == "Message 49")
        #expect((viewModel.chatError != nil) == failed)
        if failed { #expect(viewModel.chatItems.last?.id == "error") }
        let messages = viewModel.window.messages.map(\.localID)
        viewModel.syncLiveCallMessages()
        #expect(viewModel.window.messages.map(\.localID) == messages)
        #expect((viewModel.chatError != nil) == failed)
    }
}
