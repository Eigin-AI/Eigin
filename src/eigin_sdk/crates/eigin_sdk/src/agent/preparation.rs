//! Initial preparation for hosts running the standard Eigin turn.
use super::tool_availability::{TurnToolCatalog, available_turn_tools};
use crate::{
    context::{ContextPagingPolicy, default_paging_policy},
    conversation::*,
    model_catalog::ModelCatalog,
    prompts::catalog::PromptCatalog,
    system_hints::*,
};
use std::{collections::HashMap, sync::Arc};

const UNKNOWN_CONTEXT_WINDOW: i64 = 128_000;
const COMPACT_CONTEXT_LIMIT: i64 = 16_000;
const DEFAULT_OUTPUT_RESERVATION: i64 = 4096;

/// Agent-owned text included in the stable system prefix.
#[derive(uniffi::Record)]
pub struct TurnIdentity {
    pub name: String,
    pub emoji: String,
    pub identity: String,
    pub soul: String,
    pub user: String,
}

/// Catalog-derived policy shared by native adapters and request preparation.
#[derive(uniffi::Record)]
pub struct TurnModelProfile {
    pub small: bool,
    pub context_window: i64,
    pub supports_vision: bool,
    pub display_name: String,
    pub paging: ContextPagingPolicy,
}

/// Resolve the effective request model, including unknown-model fallback budgets.
#[uniffi::export]
pub fn turn_model_profile(model: String) -> TurnModelProfile {
    let entry = ModelCatalog::default_catalog()
        .lookup(model.clone())
        .map(|m| m.entry);
    let window = entry
        .as_ref()
        .map_or(UNKNOWN_CONTEXT_WINDOW, |e| e.context_window);
    TurnModelProfile {
        small: window <= COMPACT_CONTEXT_LIMIT,
        context_window: window,
        supports_vision: entry.as_ref().is_some_and(|e| e.supports_vision),
        paging: default_paging_policy(
            window,
            entry
                .as_ref()
                .and_then(|e| e.max_output)
                .unwrap_or(DEFAULT_OUTPUT_RESERVATION),
        ),
        display_name: entry.map_or(model, |e| e.display_name),
    }
}

/// Initial outgoing messages and indices to bind from the same host catalog.
#[derive(uniffi::Record)]
pub struct PreparedAgentTurn {
    pub messages: Vec<PreparedConversationMessage>,
    pub tools: Vec<u64>,
    pub compact_tool_refresh: bool,
}

/// Portable facts for one initial preparation; handles and credentials stay with the host.
#[derive(uniffi::Record)]
pub struct TurnPreparationRequest {
    pub model: String,
    pub identity: TurnIdentity,
    pub history: Vec<ConversationMessage>,
    pub facts: SystemHintTurn,
    pub tools: TurnToolCatalog,
}

/// Single-turn selection, static prefix and cancellable host hint acquisition.
#[derive(uniffi::Object)]
pub struct TurnPreparation {
    selected: SelectedConversation,
    prefix: String,
    vision: bool,
    tools: Vec<u64>,
    compact_tool_refresh: bool,
    skill_discovery: bool,
    hints: Arc<SystemHintOperation>,
}

#[uniffi::export]
impl TurnPreparation {
    /// Select history before giving the Gatekeeper its scoped conversation.
    #[uniffi::constructor]
    pub fn new(
        request: TurnPreparationRequest,
        composer: Arc<SystemHintComposer>,
        host: Box<dyn SystemHintHost>,
    ) -> Result<Arc<Self>, ConversationPreparationError> {
        let TurnPreparationRequest {
            model,
            identity,
            history,
            mut facts,
            tools: mut catalog,
        } = request;
        let profile = turn_model_profile(model);
        let selected = conversation_select(history)?;
        if let Some(skills) = &facts.agent.skills {
            catalog
                .active_integrations
                .retain(|cap| skills.connected_capabilities.contains(cap));
        }
        prepare_hint_facts(&mut facts, &selected, &profile);
        let prefix = system_prefix(identity, profile.small);
        let names: Vec<_> = catalog
            .candidates
            .iter()
            .map(|candidate| candidate.name.clone())
            .collect();
        let tools = available_turn_tools(profile.small, catalog);
        let selected_name = |name: &str| tools.iter().any(|i| names[*i as usize] == name);
        let skill_discovery = selected_name("activate_skill") && selected_name("search_skills");
        let compact_tool_refresh = profile.small
            && facts.conversation.interaction.mode != Some(SystemHintInteractionMode::LiveCall);
        Ok(Arc::new(Self {
            selected,
            prefix,
            vision: profile.supports_vision,
            tools,
            skill_discovery,
            compact_tool_refresh,
            hints: SystemHintOperation::new(composer, facts, host),
        }))
    }

    /// Gather hints once and produce request-local messages with source provenance.
    pub async fn run(&self) -> Result<PreparedAgentTurn, SystemHintError> {
        self.hints
            .finish_with(self.skill_discovery, |hint| {
                let messages = conversation_prepare(
                    self.selected.clone(),
                    ConversationPreparationOptions {
                        system_prompt: self.prefix.clone(),
                        system_hint: hint,
                        supports_vision: self.vision,
                    },
                );
                PreparedAgentTurn {
                    messages,
                    tools: self.tools.clone(),
                    compact_tool_refresh: self.compact_tool_refresh,
                }
            })
            .await
    }

    /// Cancel pending host reads and effects.
    pub fn cancel(&self) {
        self.hints.cancel();
    }
}

fn prepare_hint_facts(
    facts: &mut SystemHintTurn,
    selected: &SelectedConversation,
    profile: &TurnModelProfile,
) {
    facts.conversation.messages = selected
        .messages
        .iter()
        .map(|message| HintMessage {
            role: system_hint_message_role(message.role.clone()),
            content: message.content.clone(),
        })
        .collect();
    facts.runtime.profile = if profile.small {
        SystemHintProfile::Small
    } else {
        SystemHintProfile::Full
    };
    if let Some(model) = &mut facts.runtime.model {
        model.model_name = profile.display_name.clone();
    }
}

fn system_prefix(identity: TurnIdentity, small: bool) -> String {
    let mut parameters = HashMap::from([
        ("name".to_owned(), identity.name),
        ("emoji".to_owned(), identity.emoji),
        ("identity".to_owned(), identity.identity),
        ("user".to_owned(), identity.user),
    ]);
    let template = if small {
        "system/small.jinja"
    } else {
        parameters.insert("soul".into(), identity.soul);
        "system/main.jinja"
    };
    PromptCatalog::default_catalog()
        .render(template.into(), parameters)
        .expect("embedded system prompt contract")
}
