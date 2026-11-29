use super::types::*;
use crate::prompts::catalog::PromptCatalogError;
use crate::system_hints::{HintMessageRole, SystemHintProfile, render};

struct GuidanceDefinition {
    id: &'static str,
    cooldown: f64,
    burst: u64,
    priority: u8,
    capability: GuidanceCapability,
}

const DEFINITIONS: [GuidanceDefinition; 5] = [
    GuidanceDefinition {
        id: "revisit_core_docs",
        cooldown: 3.0 * 86400.0,
        burst: 8,
        priority: 5,
        capability: GuidanceCapability::CoreDocuments,
    },
    GuidanceDefinition {
        id: "collect_knowledge",
        cooldown: 86400.0,
        burst: 4,
        priority: 6,
        capability: GuidanceCapability::Knowledge,
    },
    GuidanceDefinition {
        id: "self_configure",
        cooldown: 7.0 * 86400.0,
        burst: 8,
        priority: 3,
        capability: GuidanceCapability::Configuration,
    },
    GuidanceDefinition {
        id: "capability_spaces",
        cooldown: 14.0 * 86400.0,
        burst: 8,
        priority: 1,
        capability: GuidanceCapability::Spaces,
    },
    GuidanceDefinition {
        id: "introduce_initiative",
        cooldown: 86400.0,
        burst: 8,
        priority: 7,
        capability: GuidanceCapability::Initiatives,
    },
];

/// Selects guidance and its next history entry without accessing durable storage.
/// `None` history means the domain is disconnected; an empty slice means no deliveries.
pub fn select_guidance(
    context: &GuidanceContext,
    messages: &[crate::system_hints::HintMessage],
    history: Option<&[GuidanceHistoryEntry]>,
    now: f64,
    profile: SystemHintProfile,
) -> Result<Option<GuidanceDelivery>, PromptCatalogError> {
    if profile == SystemHintProfile::Small
        || !context.bootstrap_complete
        || !messages
            .iter()
            .any(|message| message.role == HintMessageRole::Assistant)
    {
        return Ok(None);
    }
    let Some(history) = history else {
        return Ok(None);
    };
    let selected = DEFINITIONS
        .iter()
        .filter(|definition| {
            if !context.capabilities.contains(&definition.capability) {
                return false;
            }
            let applicable = match definition.id {
                "collect_knowledge" => messages.len() >= 6,
                "capability_spaces" => !context.has_spaces,
                "introduce_initiative" => {
                    context.is_reactive
                        && !context.proactivity_decided
                        && context
                            .capabilities
                            .contains(&GuidanceCapability::Configuration)
                }
                _ => true,
            };
            applicable
                && history
                    .iter()
                    .find(|entry| entry.id == definition.id)
                    .is_none_or(|entry| {
                        now - entry.last_delivery >= definition.cooldown
                            || entry.show_count < definition.burst
                    })
        })
        .max_by_key(|definition| definition.priority);
    let Some(selected) = selected else {
        return Ok(None);
    };
    let previous = history.iter().find(|entry| entry.id == selected.id);
    let show_count = previous
        .filter(|entry| now - entry.last_delivery < selected.cooldown)
        .map_or(1, |entry| entry.show_count.saturating_add(1));
    Ok(Some(GuidanceDelivery {
        body: render(&format!("chat/{}", selected.id), &[])?,
        history_entry: GuidanceHistoryEntry {
            id: selected.id.into(),
            last_delivery: now,
            show_count,
        },
    }))
}
