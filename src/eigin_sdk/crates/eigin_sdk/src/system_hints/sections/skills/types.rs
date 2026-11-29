/// Skill facts supplied by a catalog, independently of storage or execution.
#[derive(Clone, Debug, uniffi::Record)]
pub struct HintSkill {
    pub id: String,
    pub name: String,
    pub instruction: String,
    pub summary: String,
    pub always_active: bool,
    pub required_capabilities: Vec<String>,
    pub connection_preset_name: Option<String>,
}

/// Connection options in the host's capability catalog order.
#[derive(Clone, Debug, uniffi::Record)]
pub struct HintCapabilityProviders {
    pub capability: String,
    pub provider_names: Vec<String>,
}

/// A skill preparation failure; the host supplies its localized error description.
#[derive(Clone, Debug, uniffi::Record)]
pub struct HintUnavailableSkill {
    pub name: String,
    pub reason: String,
}

/// Connected skill definitions and execution facts for a turn.
#[derive(Default, uniffi::Record)]
pub struct HintSkills {
    pub flow: Option<HintFlow>,
    pub catalog: Vec<HintSkill>,
    pub active_ids: Vec<String>,
    pub connected_capabilities: Vec<String>,
    pub declined_capabilities: Vec<String>,
    pub capability_providers: Vec<HintCapabilityProviders>,
    pub unavailable_active: Vec<HintUnavailableSkill>,
}

/// Stage content and its accumulated-note visibility.
#[derive(Clone, Debug, uniffi::Record)]
pub struct HintFlowStage {
    pub name: String,
    pub instructions: String,
    pub show_notes: bool,
}

/// The current flow definition and zero-based stage position.
#[derive(Clone, Debug, uniffi::Record)]
pub struct HintFlow {
    pub name: String,
    pub stages: Vec<HintFlowStage>,
    pub stage: u32,
    pub notes: Vec<String>,
}

/// Distinguishes unavailable retrieval from successful, possibly empty matches.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum HintSkillSearchResult {
    Unavailable,
    Matches { skill_ids: Vec<String> },
}

/// SDK-selected query and candidate IDs for the external relevance index.
#[derive(uniffi::Record)]
pub struct HintSkillQuery {
    pub parts: Vec<String>,
    pub eligible_ids: Vec<String>,
    pub threshold: f64,
    pub limit: u64,
    pub has_context: bool,
}
