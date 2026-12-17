import EiginSDKBindings

public extension EiginSDK.Experimental {
    /// Request-local message preparation and assistant reply display.
    enum Conversation {
        public typealias PreparationError = ConversationPreparationError
        public typealias Message = ConversationMessage
        public typealias AttachmentReference = ConversationAttachmentReference
        public typealias Selection = SelectedConversation
        public typealias Options = ConversationPreparationOptions
        public typealias PreparedMessage = PreparedConversationMessage
        public typealias Origin = PreparedConversationOrigin
        public typealias Hint = SystemHint

        /// One display block with a message-relative identity.
        public typealias ContentBlock = ConversationContentBlock
        /// Display treatment and metadata for a block.
        public typealias BlockKind = ConversationBlockKind
        /// Markdown headings from H1 through H6.
        public typealias HeadingLevel = ConversationHeadingLevel
        /// A provider with native attribution.
        public typealias AttributionSource = ConversationAttributionSource
        /// An attribution fence in the original message.
        public typealias AttributionMarker = ConversationAttributionMarker

        /// Splits a full reply snapshot, withholding unresolved candidates while streaming.
        public static func splitContentBlocks(
            _ text: String,
            messageID: String,
            isStreaming: Bool = false
        ) -> [ContentBlock] {
            conversationSplitContentBlocks(text: text, messageId: messageID, isStreaming: isStreaming)
        }

        /// Finds attribution fences as half-open line ranges. LF, CRLF and CR each count as one break.
        public static func attributionMarkers(in text: String) -> [AttributionMarker] {
            conversationAttributionMarkers(text: text)
        }

        /// Selects active history and assigns original snapshot indices.
        public static func select(_ history: [Message]) throws -> Selection {
            try conversationSelect(history: history)
        }

        /// Prepares messages using externally gathered prompt content and capabilities.
        public static func prepare(_ selected: Selection, options: Options) -> [PreparedMessage] {
            conversationPrepare(selected: selected, options: options)
        }

        /// Places a hint in an already assembled request without repeating preparation.
        public static func appendHint(_ hint: Hint, to messages: [PreparedMessage]) -> [PreparedMessage] {
            conversationAppendHint(messages: messages, hint: hint)
        }
    }
}
