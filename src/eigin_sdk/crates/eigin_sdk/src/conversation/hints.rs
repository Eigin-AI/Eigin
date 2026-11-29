use super::{
    PreparedConversationMessage, PreparedConversationOrigin, USER_ROLE,
    types::{append_text, synthetic},
};
use std::sync::Arc;

/// Immutable instruction sections with SDK-owned system-hint tags.
#[derive(Debug, uniffi::Object)]
pub struct SystemHint {
    sections: Vec<String>,
}

#[uniffi::export]
impl SystemHint {
    /// Accepts untagged sections, preserving their content and order.
    #[uniffi::constructor]
    pub fn new(sections: Vec<String>) -> Arc<Self> {
        Arc::new(Self {
            sections: sections
                .into_iter()
                .filter(|section| !section.is_empty())
                .collect(),
        })
    }

    /// Whether this value contributes no instruction text.
    pub fn is_empty(&self) -> bool {
        self.sections.is_empty()
    }

    /// Renders the outer tags once, or an empty string for an empty value.
    pub fn render(&self) -> String {
        if self.is_empty() {
            String::new()
        } else {
            format!(
                "<system_hint>\n{}\n</system_hint>",
                self.sections.join("\n\n")
            )
        }
    }
}

/// Appends a hint to the last user message, or creates a request-only user message.
#[uniffi::export]
pub fn conversation_append_hint(
    mut messages: Vec<PreparedConversationMessage>,
    hint: Arc<SystemHint>,
) -> Vec<PreparedConversationMessage> {
    if hint.is_empty() {
        return messages;
    }
    let text = hint.render();
    if let Some(entry) = messages
        .iter_mut()
        .rev()
        .find(|m| m.message.role == USER_ROLE)
    {
        append_text(&mut entry.message, &text);
    } else {
        messages.push(synthetic(
            PreparedConversationOrigin::HintFallback,
            USER_ROLE,
            text,
        ));
    }
    messages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_hint_preserves_messages_without_creating_a_fallback() {
        let messages = vec![synthetic(
            PreparedConversationOrigin::Supplied,
            "user",
            "question".into(),
        )];
        assert_eq!(
            conversation_append_hint(messages.clone(), SystemHint::new(vec![])),
            messages
        );
        assert!(conversation_append_hint(vec![], SystemHint::new(vec![String::new()])).is_empty());
    }

    #[test]
    fn append_renders_sections_once_and_preserves_their_whitespace() {
        let hint = SystemHint::new(vec!["first\n".into(), String::new(), " second".into()]);
        let messages = conversation_append_hint(vec![], hint);
        assert_eq!(
            messages[0].message.content.as_deref(),
            Some("<system_hint>\nfirst\n\n\n second\n</system_hint>")
        );
        assert_eq!(messages[0].origin, PreparedConversationOrigin::HintFallback);
    }
}
