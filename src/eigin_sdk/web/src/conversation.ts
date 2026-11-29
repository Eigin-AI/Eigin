/** Request-local conversation preparation. Call initialize() before creating hints. */
export {
  SystemHint,
  conversationAppendHint,
  conversationPrepare,
  conversationSelect,
  ConversationPreparationError,
  PreparedConversationOrigin,
} from "./generated";
export type {
  SystemHintLike,
  ConversationMessage,
  ConversationAttachmentReference,
  ConversationPreparationOptions,
  SelectedConversation,
  PreparedConversationMessage,
} from "./generated";
