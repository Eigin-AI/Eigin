use super::*;

/// Explicit access identity for all per-turn host reads.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct HintScope {
    pub agent_id: String,
    pub space_id: Option<String>,
}

impl HintScope {
    /// Stable scope key for retained knowledge and host snapshot publication.
    pub fn key(&self) -> String {
        crate::knowledge::knowledge_snapshot_scope_key(
            Some(self.agent_id.clone()),
            self.space_id.clone(),
        )
    }
}

/// Message author category; custom provider roles retain their exact value.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum HintMessageRole {
    User,
    Assistant,
    System,
    Developer,
    Tool,
    Other { value: String },
}

/// Converts exact standard role names while preserving custom names and casing.
#[uniffi::export]
pub fn system_hint_message_role(value: String) -> HintMessageRole {
    match value.as_str() {
        "user" => HintMessageRole::User,
        "assistant" => HintMessageRole::Assistant,
        "system" => HintMessageRole::System,
        "developer" => HintMessageRole::Developer,
        "tool" => HintMessageRole::Tool,
        _ => HintMessageRole::Other { value },
    }
}

/// Selected request-history text; missing content stays distinct from an empty message.
#[derive(Clone, Debug, uniffi::Record)]
pub struct HintMessage {
    pub role: HintMessageRole,
    pub content: Option<String>,
}

/// Typed turn facts grouped by domain. Missing domains are disconnected.
#[derive(uniffi::Record)]
pub struct SystemHintTurn {
    pub conversation: HintConversation,
    pub runtime: HintRuntime,
    pub agent: HintAgentContext,
    pub sources: HintSources,
}

/// Selected conversation and its current interaction facts.
#[derive(uniffi::Record)]
pub struct HintConversation {
    pub scope: HintScope,
    pub chat_id: Option<String>,
    pub messages: Vec<HintMessage>,
    pub space: Option<SystemHintSpace>,
    pub interaction: HintInteraction,
}

/// Facts about how the user is interacting with the agent.
#[derive(Default, uniffi::Record)]
pub struct HintInteraction {
    pub language: Option<String>,
    pub mode: Option<SystemHintInteractionMode>,
    pub vocabulary: Option<Vec<HintVocabularyEntry>>,
}

/// Evaluation time, presentation locale, and inference environment.
#[derive(uniffi::Record)]
pub struct HintRuntime {
    pub now: f64,
    pub profile: SystemHintProfile,
    pub locale: String,
    pub environment: Option<SystemHintEnvironment>,
    pub model: Option<SystemHintModel>,
}

/// Connected agent domains supplied with the turn.
#[derive(Default, uniffi::Record)]
pub struct HintAgentContext {
    pub skills: Option<HintSkills>,
    pub intents: Option<Vec<HintIntent>>,
    pub guidance: Option<GuidanceContext>,
}

/// Availability of domains available through host reads.
#[derive(Default, uniffi::Record)]
pub struct HintSources {
    pub knowledge: bool,
    pub initiatives: bool,
}

/// Section-specific data requests; hosts never render a section through this contract.
#[derive(uniffi::Enum)]
pub enum SystemHintDataRequest {
    Knowledge,
    Embedding { query: String },
    SkillSearch { query: HintSkillQuery },
    GuidanceHistory,
    ValidateKnowledge { access_revision: String },
    Initiative,
}

/// Typed read results, including normal unavailable-source outcomes.
#[derive(uniffi::Enum)]
#[allow(clippy::large_enum_variant)] // UniFFI transports records by value.
pub enum SystemHintDataResult {
    Knowledge {
        snapshot: Option<AuthorizedKnowledgeSnapshot>,
    },
    Embedding {
        vector: Vec<f64>,
    },
    Skills {
        result: HintSkillSearchResult,
    },
    GuidanceHistory {
        entries: Option<Vec<GuidanceHistoryEntry>>,
    },
    KnowledgeValidated {
        valid: bool,
    },
    Initiative {
        snapshot: Option<HintInitiative>,
    },
}

/// Durable host changes requested during composition.
#[derive(uniffi::Enum)]
pub enum SystemHintEffect {
    RecordGuidance {
        expected: Option<GuidanceHistoryEntry>,
        delivery: GuidanceHistoryEntry,
    },
}

/// Result of a durable host change.
#[derive(uniffi::Enum)]
pub enum SystemHintEffectResult {
    GuidanceRecorded { accepted: bool },
}

/// Composition failures are distinct from optional-source unavailability.
#[derive(Clone, Debug, thiserror::Error, uniffi::Error)]
pub enum SystemHintError {
    #[error("Composition cancelled")]
    Cancelled,
    #[error("Composer already has an active operation")]
    Busy,
    #[error("Operation already started")]
    AlreadyStarted,
    #[error("Invalid hint configuration: {message}")]
    Configuration { message: String },
    #[error("Invalid host result: {message}")]
    Host { message: String },
    #[error("Knowledge access changed during composition")]
    AccessChanged,
    #[error("Prompt rendering failed: {message}")]
    Prompt { message: String },
}

impl From<crate::prompts::catalog::PromptCatalogError> for SystemHintError {
    fn from(error: crate::prompts::catalog::PromptCatalogError) -> Self {
        Self::Prompt {
            message: error.to_string(),
        }
    }
}
