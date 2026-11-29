/// Domain capability required by a built-in guidance entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum GuidanceCapability {
    CoreDocuments,
    Knowledge,
    Configuration,
    Spaces,
    Initiatives,
}

/// Conversation facts and connected domains used by guidance selection.
#[derive(Clone, uniffi::Record)]
pub struct GuidanceContext {
    pub bootstrap_complete: bool,
    pub has_spaces: bool,
    pub is_reactive: bool,
    pub proactivity_decided: bool,
    pub capabilities: Vec<GuidanceCapability>,
}

/// A persisted per-agent delivery entry; timestamps use Unix seconds.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GuidanceHistoryEntry {
    pub id: String,
    pub last_delivery: f64,
    pub show_count: u64,
}

/// Selected output and the delivery update to persist at evaluation time.
#[derive(Debug, uniffi::Record)]
pub struct GuidanceDelivery {
    pub body: String,
    pub history_entry: GuidanceHistoryEntry,
}
