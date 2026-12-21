use super::{ASSISTANT_ROLE, USER_ROLE};
use crate::prompts::catalog::PromptCatalog;
use unicode_segmentation::UnicodeSegmentation;

/// How the current title was assigned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ConversationTitleOrigin {
    None,
    Seeded,
    Generated,
    Edited,
}

/// Latest persisted title, read again after inference.
#[derive(Debug, uniffi::Record)]
pub struct ConversationTitleState {
    pub text: String,
    pub origin: ConversationTitleOrigin,
}

impl ConversationTitleState {
    fn replaceable(&self) -> bool {
        matches!(
            self.origin,
            ConversationTitleOrigin::None | ConversationTitleOrigin::Seeded
        )
    }
}

/// Host event that can start a title request.
#[derive(Debug, uniffi::Enum)]
pub enum ConversationTitleTrigger {
    TurnFinished,
    AppActivated,
    CallEnded,
}

/// Original message text before request-only hints are appended.
#[derive(Debug, uniffi::Record)]
pub struct ConversationTitleMessage {
    pub role: String,
    pub content: Option<String>,
}

/// Send the system and user messages in order and return this request with the output.
#[derive(Debug, PartialEq, Eq, uniffi::Record)]
pub struct ConversationTitleRequest {
    pub system: String,
    pub user: String,
    pub is_retry: bool,
}

/// Next host action after a successful completion stream.
#[derive(Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ConversationTitleOutcome {
    Stop,
    Apply { title: String },
    Retry { request: ConversationTitleRequest },
}

/// Remove wrapping quotes and cap at 40 graphemes, preferring a space boundary.
#[uniffi::export]
pub fn conversation_sanitize_title(raw: &str) -> Option<String> {
    let text = raw.trim();
    if matches!(text, "\"" | "'") {
        return None;
    }
    let text = ['"', '\'']
        .into_iter()
        .find_map(|quote| text.strip_prefix(quote)?.strip_suffix(quote))
        .unwrap_or(text)
        .trim();
    let Some((end, _)) = text.grapheme_indices(true).nth(40) else {
        return (!text.is_empty()).then(|| text.to_owned());
    };
    let prefix = &text[..end];
    let boundary = prefix.grapheme_indices(true).rev().find(|(_, g)| *g == " ");
    Some(prefix[..boundary.map_or(end, |(index, _)| index)].to_owned())
}

/// Seed an empty title from the first sentence of the original user text.
#[uniffi::export]
pub fn conversation_seed_title(state: ConversationTitleState, text: &str) -> Option<String> {
    if !state.replaceable() || !state.text.is_empty() {
        return None;
    }
    conversation_sanitize_title(text.trim().split(['.', '?', '!', '\n']).next()?)
}

fn ready(trigger: ConversationTitleTrigger, messages: &[ConversationTitleMessage]) -> bool {
    match trigger {
        ConversationTitleTrigger::TurnFinished => messages
            .iter()
            .filter(|m| m.role == ASSISTANT_ROLE)
            .nth(3)
            .is_some(),
        ConversationTitleTrigger::AppActivated => !messages.is_empty(),
        ConversationTitleTrigger::CallEnded => true,
    }
}

fn request(user: String, is_retry: bool) -> ConversationTitleRequest {
    let name = if is_retry {
        "title/retry.jinja"
    } else {
        "title/first.jinja"
    };
    let prompt = PromptCatalog::default_catalog()
        .render(name.to_owned(), Default::default())
        .expect("embedded title prompt must render");
    ConversationTitleRequest {
        system: prompt.trim().to_owned(),
        user,
        is_retry,
    }
}

/// Prepare an independent background request when the current title and event allow it.
#[uniffi::export]
pub fn conversation_start_title(
    state: ConversationTitleState,
    trigger: ConversationTitleTrigger,
    messages: Vec<ConversationTitleMessage>,
) -> Option<ConversationTitleRequest> {
    if !state.replaceable() || !ready(trigger, &messages) {
        return None;
    }
    let summary = messages
        .iter()
        .filter(|m| matches!(m.role.as_str(), USER_ROLE | ASSISTANT_ROLE))
        .filter_map(|m| m.content.as_deref())
        .take(6)
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("\n");
    Some(request(summary, false))
}

/// Evaluate completed output against fresh state. Cancelled or failed streams should be discarded.
#[uniffi::export]
pub fn conversation_finish_title(
    state: ConversationTitleState,
    previous: ConversationTitleRequest,
    output: &str,
) -> ConversationTitleOutcome {
    use ConversationTitleOutcome::*;
    if !state.replaceable() {
        return Stop;
    }
    match conversation_sanitize_title(output) {
        Some(title) => Apply { title },
        None if !previous.is_retry => Retry {
            request: request(previous.user, true),
        },
        None => Stop,
    }
}
