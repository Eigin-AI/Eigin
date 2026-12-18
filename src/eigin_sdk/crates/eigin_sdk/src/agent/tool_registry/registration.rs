use super::{GrantCapability, McpTool, SdkTool};
use crate::inference::InferenceToolDefinition;
use std::sync::Arc;

/// An explicit implementation; a model-provided name never selects a transport.
#[derive(Clone, uniffi::Enum)]
pub enum ToolBinding {
    Host {
        handle: String,
        definition: InferenceToolDefinition,
    },
    Sdk {
        tool: SdkTool,
    },
    Mcp {
        tool: Arc<McpTool>,
    },
}

impl ToolBinding {
    pub(super) fn definition(&self) -> InferenceToolDefinition {
        match self {
            Self::Host { definition, .. } => definition.clone(),
            Self::Sdk { tool } => tool.definition(),
            Self::Mcp { tool } => tool.definition(),
        }
    }
}

/// Host-selected candidate and its permission facts.
#[derive(Clone, uniffi::Record)]
pub struct ToolRegistration {
    pub binding: ToolBinding,
    pub capabilities: Vec<GrantCapability>,
    pub interactive: bool,
}
