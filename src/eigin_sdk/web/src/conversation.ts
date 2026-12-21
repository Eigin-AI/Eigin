/** Request-local conversation preparation. Call initialize() before creating hints. */
export {
  SystemHint,
  conversationAppendHint,
  conversationPrepare,
  PreparedConversationOrigin,
} from "./generated";
export type {
  SystemHintLike,
  ConversationMessage,
  ConversationAttachmentReference,
  ConversationPreparationOptions,
  PreparedConversationMessage,
} from "./generated";
