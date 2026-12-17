import EiginSDK

typealias ContentBlock = EiginSDK.Experimental.Conversation.ContentBlock

extension ContentBlock {
    /// Splits the current assistant reply snapshot for rendering or history prewarming.
    static func split(
        _ text: String,
        messageID: String,
        isStreaming: Bool = false
    ) -> [ContentBlock] {
        EiginSDK.Experimental.Conversation.splitContentBlocks(
            text, messageID: messageID, isStreaming: isStreaming
        )
    }
}

extension EiginSDK.Experimental.Conversation.BlockKind {
    /// Whether the shared Markdown renderer draws this kind.
    var usesMarkdownRenderer: Bool {
        switch self {
        case .paragraph, .list: true
        case .code, .table, .divider, .heading, .math, .image, .eigin: false
        }
    }
}
