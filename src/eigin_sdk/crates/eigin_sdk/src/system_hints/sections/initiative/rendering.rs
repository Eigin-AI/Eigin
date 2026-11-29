use super::preparations::{iso_timestamp, preparation_findings};
use super::types::*;
use crate::prompts::catalog::{PromptCatalog, PromptCatalogError};
use crate::system_hints::{HintMessageRole, SystemHintProfile};
use std::collections::HashSet;
use unicode_segmentation::UnicodeSegmentation;

fn prompt(name: &str, parameters: &[(&str, &str)]) -> Result<String, PromptCatalogError> {
    // Initiative source templates retain their trailing whitespace.
    PromptCatalog::default_catalog().render(
        format!("hints/initiative/{name}.jinja"),
        parameters
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    )
}

fn uuid_key(id: &str) -> Option<uuid::Uuid> {
    uuid::Uuid::parse_str(id).ok()
}

fn same_id(a: &str, b: &str) -> bool {
    match (uuid_key(a), uuid_key(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

fn same_space(a: &Option<String>, b: &Option<String>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => same_id(a, b),
        (None, None) => true,
        _ => false,
    }
}

fn has_intent(ids: &[String], id: &str) -> bool {
    ids.iter().any(|candidate| same_id(candidate, id))
}

fn prefix(value: &str, count: usize) -> String {
    value.graphemes(true).take(count).collect()
}

/// Selects applicable task, history and findings before rendering initiative context.
pub fn initiative_hint(
    initiative: &HintInitiative,
    agent_id: &str,
    space_id: &Option<String>,
    chat_id: Option<&str>,
    has_user_message: bool,
    now: f64,
    profile: SystemHintProfile,
) -> Result<Option<String>, PromptCatalogError> {
    let occurrence = &initiative.occurrence;
    if !chat_id.is_some_and(|id| same_id(id, &occurrence.chat_id))
        || !same_id(agent_id, &initiative.delivery_agent_id)
        || !same_space(space_id, &initiative.delivery_space_id)
    {
        return Ok(None);
    }
    let initial = !occurrence.completed && !has_user_message;
    if initial && !initiative.delivery_valid {
        return prompt("stale", &[]).map(Some);
    }
    let prepared = preparation_findings(initiative.preparations.as_ref());
    let mut findings: Vec<_> = prepared
        .iter()
        .filter(|finding| {
            finding
                .intent_ids
                .iter()
                .any(|id| uuid_key(id).is_some() && has_intent(&occurrence.intent_ids, id))
        })
        .collect();
    findings.sort_by(|a, b| {
        b.observed_at
            .unwrap_or(f64::NEG_INFINITY)
            .total_cmp(&a.observed_at.unwrap_or(f64::NEG_INFINITY))
    });
    let findings = findings
        .into_iter()
        .take(if profile == SystemHintProfile::Small {
            2
        } else {
            5
        })
        .map(|finding| {
            prompt(
                "finding",
                &[
                    ("entryID", &finding.id),
                    (
                        "observedAt",
                        finding.observed_display.as_deref().unwrap_or("unknown"),
                    ),
                    (
                        "sources",
                        &prefix(finding.sources_display.as_deref().unwrap_or("unknown"), 600),
                    ),
                    (
                        "content",
                        &prefix(finding.content_display.as_deref().unwrap_or(""), 1000),
                    ),
                ],
            )
        })
        .collect::<Result<Vec<_>, _>>()?
        .join("\n\n");
    let tasks = initiative
        .tasks
        .iter()
        .map(|task| {
            prompt(
                "task",
                &[
                    ("intentID", &task.intent_id),
                    ("instructions", &task.instructions),
                ],
            )
        })
        .collect::<Result<Vec<_>, _>>()?
        .join("\n");
    let policy = prompt(if initial { "current" } else { "historical" }, &[])?;
    let outputs = history(initiative, agent_id, space_id, now, profile)?;
    prompt(
        "main",
        &[
            ("policy", &policy),
            ("tasks", &tasks),
            ("outputs", &outputs),
            ("findings", &findings),
        ],
    )
    .map(Some)
}

fn history(
    initiative: &HintInitiative,
    agent: &str,
    space: &Option<String>,
    now: f64,
    profile: SystemHintProfile,
) -> Result<String, PromptCatalogError> {
    let current = &initiative.occurrence;
    let mut candidates: Vec<_> = initiative
        .history
        .iter()
        .filter_map(|previous| {
            if same_id(&previous.chat_id, &current.chat_id)
                || !same_id(&previous.agent_id, agent)
                || !same_space(&previous.space_id, space)
                || previous.started_at.unwrap_or(f64::NEG_INFINITY)
                    >= current.started_at.unwrap_or(now)
            {
                return None;
            }
            let mut messages: Vec<_> = previous
                .messages
                .iter()
                .filter(|message| {
                    previous
                        .output_message_ids
                        .iter()
                        .any(|id| same_id(id, &message.id))
                        && message.role == HintMessageRole::Assistant
                        && !message.is_compaction_summary
                        && !message.content.is_empty()
                })
                .collect();
            messages.sort_by(|a, b| a.at.total_cmp(&b.at));
            (!messages.is_empty()).then_some((previous, messages))
        })
        .collect();
    candidates.sort_by(|a, b| b.1.last().unwrap().at.total_cmp(&a.1.last().unwrap().at));
    let mut intents = current.intent_ids.clone();
    intents.sort_by_key(|id| {
        uuid_key(id)
            .map(|id| id.to_string().to_uppercase())
            .unwrap_or_else(|| id.clone())
    });
    intents.dedup_by(|a, b| same_id(a, b));
    let per_intent: Vec<Vec<_>> = intents
        .iter()
        .map(|id| {
            candidates
                .iter()
                .filter(|(previous, _)| has_intent(&previous.intent_ids, id))
                .take(3)
                .collect()
        })
        .collect();
    let mut selected = vec![];
    let mut seen = HashSet::new();
    for index in 0..3 {
        for history in &per_intent {
            if let Some(entry) = history.get(index)
                && seen.insert(entry.0.id.clone())
            {
                selected.push(*entry);
            }
        }
    }
    let mut remaining: usize = if profile == SystemHintProfile::Small {
        2500
    } else {
        7000
    };
    let allowance = remaining / selected.len().clamp(1, 20);
    let mut sections = vec![];
    for (previous, messages) in selected {
        let state = if previous.completed {
            "completed"
        } else {
            "partial"
        };
        let header = prompt(
            "output",
            &[
                ("state", state),
                ("chatID", &previous.chat_id),
                ("excerpt", ""),
            ],
        )?;
        let budget = 2400
            .min(allowance)
            .min(remaining)
            .saturating_sub(header.graphemes(true).count() + 2);
        if budget == 0 {
            continue;
        }
        let text = messages
            .iter()
            .map(|m| {
                format!(
                    "{}: {}",
                    iso_timestamp(m.at).unwrap_or_else(|| "unknown".into()),
                    m.content
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let count = text.graphemes(true).count();
        let excerpt: String = text
            .graphemes(true)
            .skip(count.saturating_sub(budget))
            .collect();
        let section = prompt(
            "output",
            &[
                ("state", state),
                ("chatID", &previous.chat_id),
                ("excerpt", &excerpt),
            ],
        )?;
        remaining = remaining.saturating_sub(section.graphemes(true).count() + 2);
        sections.push(section);
    }
    Ok(sections.join("\n\n"))
}
