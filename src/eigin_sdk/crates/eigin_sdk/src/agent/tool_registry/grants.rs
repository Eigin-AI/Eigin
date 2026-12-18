use crate::agent::CallPermission;
use std::collections::{HashMap, HashSet};

/// Permission key shared by stored grants and tool capabilities.
pub type ToolKey = String;

/// Metadata for a permission key supplied by the registered implementation.
#[derive(Clone, uniffi::Record)]
pub struct GrantCapability {
    pub key: ToolKey,
    pub default_permission: CallPermission,
    pub user_configurable: bool,
    pub discovered: bool,
}

/// The host selects a scope for its explicit inventory. Ordinary space chats use Chat.
#[derive(Clone, Copy, Default, uniffi::Enum)]
pub enum ToolGrantScope {
    #[default]
    Chat,
    Onboarding,
    SpaceSetup,
    /// A restricted inventory already authorized by the host, such as a skill catalog.
    Preauthorized,
}

/// Stored grants and presentation facts for this snapshot.
#[derive(Clone, Default, uniffi::Record)]
pub struct GrantContext {
    pub built_in: HashMap<ToolKey, CallPermission>,
    pub discovered: HashMap<ToolKey, CallPermission>,
    pub chat: Vec<ToolKey>,
    pub can_prompt: bool,
    pub scope: ToolGrantScope,
}

/// Resolve stored grants identically during candidate selection and at dispatch.
#[uniffi::export]
pub fn tool_permission(grants: GrantContext, capabilities: Vec<GrantCapability>) -> CallPermission {
    grants.permission(&capabilities, &HashSet::new())
}

impl GrantContext {
    pub(super) fn allows(&self, caps: &[GrantCapability]) -> bool {
        self.permission(caps, &HashSet::new()) != CallPermission::Never
    }

    pub(crate) fn permission(
        &self,
        caps: &[GrantCapability],
        extra: &HashSet<ToolKey>,
    ) -> CallPermission {
        use CallPermission::*;
        match self.scope {
            ToolGrantScope::Chat => {}
            ToolGrantScope::Onboarding
            | ToolGrantScope::SpaceSetup
            | ToolGrantScope::Preauthorized => return Always,
        }
        if caps.iter().any(|c| !c.user_configurable) {
            return Always;
        }
        let effective = |c: &GrantCapability, permission| {
            if permission == Ask && (extra.contains(&c.key) || self.chat.contains(&c.key)) {
                Always
            } else {
                permission
            }
        };
        if let Some(cap) = caps.iter().find(|c| c.discovered) {
            let level = self
                .discovered
                .get(&cap.key)
                .or_else(|| self.built_in.get("mcp_server"));
            return effective(cap, level.copied().unwrap_or(Ask));
        }
        let mut result = if caps.is_empty() { Ask } else { Always };
        for cap in caps {
            let level = self
                .built_in
                .get(&cap.key)
                .copied()
                .unwrap_or(cap.default_permission);
            match effective(cap, level) {
                Never => return Never,
                Ask => result = Ask,
                Always => {}
            }
        }
        result
    }
}
