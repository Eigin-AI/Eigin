use super::*;
use crate::inference::InferenceToolDefinition;
use std::collections::HashSet;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// An invalid inventory cannot be advertised.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum RegistryError {
    #[error("Missing or duplicate tool name: {name}")]
    InvalidName { name: String },
}

struct RegisteredTool {
    definition: InferenceToolDefinition,
    registration: ToolRegistration,
}

impl RegisteredTool {
    fn available(&self) -> bool {
        match &self.registration.binding {
            ToolBinding::Mcp { tool } => tool.is_current(),
            _ => true,
        }
    }
}

/// Executable snapshot shared by request preparation and tool dispatch.
#[derive(uniffi::Object)]
pub struct TurnToolRegistry {
    tools: Vec<RegisteredTool>,
    pub(crate) grants: GrantContext,
    revoked: AtomicBool,
    pub(crate) pending_http_requests: PendingHttpRequests,
}

#[uniffi::export]
impl TurnToolRegistry {
    /// Bind definitions and implementations together, preserving caller order.
    #[uniffi::constructor]
    pub fn new(
        tools: Vec<ToolRegistration>,
        grants: GrantContext,
    ) -> Result<Arc<Self>, RegistryError> {
        // Every tool needs a unique, non-empty name so a call resolves to exactly one implementation.
        let mut registered = Vec::with_capacity(tools.len());
        let mut names = HashSet::new();
        for registration in tools {
            let definition = registration.binding.definition();
            if definition.name.trim().is_empty() || !names.insert(definition.name.clone()) {
                return Err(RegistryError::InvalidName {
                    name: definition.name,
                });
            }
            registered.push(RegisteredTool {
                definition,
                registration,
            });
        }
        Ok(Arc::new(Self {
            tools: registered,
            grants,
            revoked: AtomicBool::new(false),
            pending_http_requests: PendingHttpRequests::default(),
        }))
    }

    /// The ordered definitions available to this request.
    pub fn inventory(&self) -> Vec<InferenceToolDefinition> {
        if self.is_revoked() {
            return Vec::new();
        }
        self.tools
            .iter()
            .filter(|tool| tool.available() && self.grants.allows(&tool.registration.capabilities))
            .map(|tool| tool.definition.clone())
            .collect()
    }

    /// Permanently revoke this inventory when grants change or tools are replaced.
    /// Pending HTTP exchanges are cancelled. A later refresh needs a new registry.
    pub fn invalidate(&self) {
        self.revoked.store(true, Ordering::Release);
        self.pending_http_requests.cancel_all();
    }
}

impl TurnToolRegistry {
    pub(crate) fn is_revoked(&self) -> bool {
        self.revoked.load(Ordering::Acquire)
    }

    pub(crate) fn resolve(&self, name: &str) -> Option<&ToolRegistration> {
        if self.is_revoked() {
            return None;
        }
        self.tools
            .iter()
            .find(|tool| tool.definition.name == name && tool.available())
            .map(|tool| &tool.registration)
    }
}
