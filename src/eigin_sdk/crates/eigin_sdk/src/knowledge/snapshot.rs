use super::{KnowledgeMemory, KnowledgeWorkspace};
use std::sync::Arc;

/// Host metadata for an entity in the authorized workspace.
#[derive(Clone, Debug, uniffi::Record)]
pub struct KnowledgeSnapshotMetadata {
    pub qualified_id: String,
    pub memory: KnowledgeMemory,
}

/// Consistently published graph and metadata for one access scope.
/// Hosts must authorize sources before publication and invalidate revoked snapshots.
#[derive(Clone, uniffi::Record)]
pub struct AuthorizedKnowledgeSnapshot {
    pub workspace: Arc<KnowledgeWorkspace>,
    pub metadata: Vec<KnowledgeSnapshotMetadata>,
    pub scope: String,
    pub access_revision: String,
}

/// Collision-safe identity for a host-authorized agent/space snapshot.
#[uniffi::export]
pub fn knowledge_snapshot_scope_key(agent_id: Option<String>, space_id: Option<String>) -> String {
    serde_json::json!([agent_id, space_id]).to_string()
}
