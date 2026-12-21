use super::{
    ConversationMessage, ConversationPreparationOptions, PreparedConversationMessage,
    PreparedConversationOrigin, SYSTEM_ROLE, attachments::strip_attachments,
    hints::conversation_append_hint, repair, types::synthetic,
};

/// Assembles request-only messages, preserving the supplied history and metadata.
#[uniffi::export]
pub fn conversation_prepare(
    mut history: Vec<ConversationMessage>,
    options: ConversationPreparationOptions,
) -> Vec<PreparedConversationMessage> {
    // Capture snapshot positions before repair can insert or remove messages.
    for (index, message) in history.iter_mut().enumerate() {
        message.source_index = Some(index as u64);
    }
    let mut messages = vec![synthetic(
        PreparedConversationOrigin::System,
        SYSTEM_ROLE,
        options.system_prompt,
    )];
    messages.extend(
        repair::repair(strip_attachments(history, options.supports_vision))
            .into_iter()
            .map(|message| {
                let origin = message
                    .source_index
                    .map_or(PreparedConversationOrigin::Supplied, |source_index| {
                        PreparedConversationOrigin::History { source_index }
                    });
                PreparedConversationMessage { origin, message }
            }),
    );
    if let Some(hint) = options.system_hint.filter(|h| !h.is_empty()) {
        messages = conversation_append_hint(messages, hint);
    }
    messages
}
