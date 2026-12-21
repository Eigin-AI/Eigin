import EiginSDK
import Foundation
import SwiftData

/// Supplies live title storage and the selected chat route to the SDK.
@MainActor
struct ChatTitleHost {
    typealias SDK = EiginSDK.Experimental.Conversation

    let chatID: UUID
    let context: ModelContext
    let baseURL: String
    let providerID: UUID
    let model: String
    let chatService: any ChatService

    func state() -> SDK.TitleState? {
        ChatLookup.find(chatID, in: context).map(ChatTitleSDKConversion.state)
    }

    func stream(_ request: SDK.TitleRequest) async throws -> AsyncThrowingStream<String, Error> {
        try await LocalGeneration.$priority.withValue(.background) {
            try await chatService.chatCompletionStream(
                baseURL: baseURL, providerID: providerID,
                messages: ChatTitleSDKConversion.messages(request), model: model
            )
        }
    }

    func save(_ title: String) {
        ChatLookup.find(chatID, in: context)?.setTitle(title, origin: .generated)
    }
}

extension Chat {
    /// Protects a manual rename from pending and future title requests.
    func rename(to title: String) {
        setTitle(title, origin: .edited)
    }

    func setTitle(_ title: String, origin: TitleOrigin) {
        self.title = title
        titleOrigin = origin
        updatedAt = .now
    }
}
