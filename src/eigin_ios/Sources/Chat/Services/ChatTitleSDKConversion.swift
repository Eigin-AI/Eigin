import EiginSDK

/// Converts persisted titles and chat messages at the conversation boundary.
enum ChatTitleSDKConversion {
    typealias SDK = EiginSDK.Experimental.Conversation

    static func state(_ chat: Chat) -> SDK.TitleState {
        let origin: SDK.TitleOrigin = switch chat.titleOrigin {
        case .none: .none
        case .seeded: .seeded
        case .generated: .generated
        case .edited: .edited
        }
        return .init(text: chat.title, origin: origin)
    }

    static func message(_ message: ChatMessage) -> SDK.TitleMessage {
        .init(role: message.role, content: message.content)
    }

    static func messages(_ request: SDK.TitleRequest) -> [ChatMessage] {
        [
            ChatMessage(role: "system", content: request.system),
            ChatMessage(role: "user", content: request.user),
        ]
    }
}
