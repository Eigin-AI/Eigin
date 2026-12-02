use super::{ContextMessage, ContextPagingPolicy};

/// Stable identities accumulated across requests; the host decides which are durable.
#[derive(Default, uniffi::Record)]
pub struct RequestPageState {
    pub excluded: Vec<String>,
    pub masked: Vec<String>,
    pub hinted: Vec<String>,
    pub has_paged: bool,
}

/// Edits to one original request message. Preserve all remaining native metadata.
#[derive(uniffi::Record)]
pub struct RequestPageMessage {
    pub index: u64,
    pub content: Option<String>,
    pub masked: bool,
}

/// Outgoing selections and state to publish only after successful host persistence.
#[derive(uniffi::Record)]
pub struct RequestPage {
    pub messages: Vec<RequestPageMessage>,
    pub state: RequestPageState,
    pub changed: bool,
    pub estimated_tokens: i64,
}

/// Complete request sizing facts, with unique identities in message order.
#[derive(uniffi::Record)]
pub struct RequestPageInput {
    pub messages: Vec<ContextMessage>,
    pub identities: Vec<String>,
    pub state: RequestPageState,
    pub policy: ContextPagingPolicy,
    pub tool_tokens: i64,
}
