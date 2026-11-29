use crate::knowledge::AuthorizedKnowledgeSnapshot;
use crate::system_hints::HintMessageRole;

/// Authorized instruction for an initiative member intent.
#[derive(Clone, Debug, uniffi::Record)]
pub struct HintInitiativeTask {
    pub intent_id: String,
    pub instructions: String,
}

/// Stored output facts; the SDK renders timestamps.
#[derive(Clone, Debug, uniffi::Record)]
pub struct HintInitiativeOutput {
    pub id: String,
    pub role: HintMessageRole,
    pub content: String,
    pub at: f64,
    pub is_compaction_summary: bool,
}

/// One scoped occurrence and its recorded output messages.
#[derive(Clone, Debug, uniffi::Record)]
pub struct HintInitiativeOccurrence {
    pub id: String,
    pub chat_id: String,
    pub agent_id: String,
    pub space_id: Option<String>,
    pub started_at: Option<f64>,
    pub completed: bool,
    pub intent_ids: Vec<String>,
    pub output_message_ids: Vec<String>,
    pub messages: Vec<HintInitiativeOutput>,
}

/// Current delivery, scoped history, and an authorized preparation workspace.
#[derive(Clone, uniffi::Record)]
pub struct HintInitiative {
    pub occurrence: HintInitiativeOccurrence,
    pub delivery_agent_id: String,
    pub delivery_space_id: Option<String>,
    pub delivery_valid: bool,
    pub tasks: Vec<HintInitiativeTask>,
    pub history: Vec<HintInitiativeOccurrence>,
    pub preparations: Option<AuthorizedKnowledgeSnapshot>,
}
