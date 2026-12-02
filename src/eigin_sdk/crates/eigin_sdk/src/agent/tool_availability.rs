use std::collections::HashSet;

/// One executable implementation supplied by the host.
#[derive(uniffi::Record)]
pub struct TurnToolCandidate {
    /// Name used in inference definitions and tool calls.
    pub name: String,
    /// Capability keys that skills use to claim this tool.
    pub keys: Vec<String>,
    /// Whether host permission policy allows exposing the tool.
    pub permitted: bool,
    /// Required integration capability; absent for built-in and MCP tools.
    pub integration: Option<String>,
}

/// Host tools and skill requirements for one availability decision.
#[derive(uniffi::Record)]
pub struct TurnToolCatalog {
    /// Candidates in the same order as the host's executable handles.
    pub candidates: Vec<TurnToolCandidate>,
    /// Tool capability keys required by active skills.
    pub active_keys: Vec<String>,
    /// Tool capability keys claimed by any installed skill.
    pub claimed_keys: Vec<String>,
    /// Connected integration capabilities required or optionally used by active skills.
    pub active_integrations: Vec<String>,
}

const COMPACT_TOOLS: &[&str] = &[
    "search_knowledge",
    "get_chat_transcript",
    "search_chat_transcript",
    "web_search",
    "web_fetch",
    "follow_up",
];

/// Returns candidate indices in registration order. Permissions and connections always apply.
/// Full profiles expose active-skill tools and unclaimed tools; compact profiles use a fixed set.
#[uniffi::export]
pub fn available_turn_tools(small: bool, catalog: TurnToolCatalog) -> Vec<u64> {
    let policy = ToolSelection {
        small,
        active_keys: catalog.active_keys.into_iter().collect(),
        claimed_keys: catalog.claimed_keys.into_iter().collect(),
        integrations: catalog.active_integrations.into_iter().collect(),
    };
    catalog
        .candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| policy.includes(candidate))
        .map(|(index, _)| index as u64)
        .collect()
}

struct ToolSelection {
    small: bool,
    active_keys: HashSet<String>,
    claimed_keys: HashSet<String>,
    integrations: HashSet<String>,
}

impl ToolSelection {
    fn includes(&self, candidate: &TurnToolCandidate) -> bool {
        if !candidate.permitted {
            return false;
        }
        if let Some(capability) = &candidate.integration
            && !self.integrations.contains(capability)
        {
            return false;
        }
        if self.small {
            return COMPACT_TOOLS.contains(&candidate.name.as_str());
        }
        if candidate.integration.is_some() {
            return true;
        }
        self.active_keys.is_empty()
            || candidate
                .keys
                .iter()
                .any(|key| self.active_keys.contains(key))
            || !candidate
                .keys
                .iter()
                .any(|key| self.claimed_keys.contains(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn candidate(name: &str, permitted: bool, integration: Option<&str>) -> TurnToolCandidate {
        TurnToolCandidate {
            name: name.into(),
            keys: vec![name.into()],
            permitted,
            integration: integration.map(str::to_owned),
        }
    }
    #[test]
    fn selects_in_registry_order_and_permissions_win() {
        let offered = || {
            vec![
                candidate("web_fetch", true, None),
                candidate("a", true, None),
                candidate("b", true, None),
                candidate("follow_up", false, None),
                candidate("mail", true, Some("email")),
                candidate("calendar", true, Some("schedule")),
                candidate("web_search", true, Some("disconnected")),
            ]
        };
        let select = |small| {
            available_turn_tools(
                small,
                TurnToolCatalog {
                    candidates: offered(),
                    active_keys: vec!["a".into()],
                    claimed_keys: vec!["a".into(), "b".into()],
                    active_integrations: vec!["email".into()],
                },
            )
        };
        assert_eq!(select(false), vec![0, 1, 4]);
        assert_eq!(select(true), vec![0]);
        assert_eq!(
            available_turn_tools(
                false,
                TurnToolCatalog {
                    candidates: offered(),
                    active_keys: vec![],
                    claimed_keys: vec!["b".into()],
                    active_integrations: vec![]
                }
            ),
            vec![0, 1, 2]
        );
    }
}
