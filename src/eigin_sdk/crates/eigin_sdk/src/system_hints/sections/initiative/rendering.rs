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

fn contains_id(ids: &[String], id: &str) -> bool {
    ids.iter().any(|candidate| same_id(candidate, id))
}

fn prefix(value: &str, count: usize) -> String {
    value.graphemes(true).take(count).collect()
}

struct Delivery<'a> {
    agent_id: &'a str,
    space_id: &'a Option<String>,
    chat_id: Option<&'a str>,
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
    let delivery = Delivery {
        agent_id,
        space_id,
        chat_id,
    };
    if !matches_delivery(initiative, &delivery) {
        return Ok(None);
    }
    let initial = !initiative.occurrence.completed && !has_user_message;
    if initial && !initiative.delivery_valid {
        return prompt("stale", &[]).map(Some);
    }
    let findings = render_findings(initiative, profile)?;
    let tasks = render_tasks(&initiative.tasks)?;
    let policy = prompt(if initial { "current" } else { "historical" }, &[])?;
    let outputs = history(initiative, &delivery, now, profile)?;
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

fn matches_delivery(initiative: &HintInitiative, delivery: &Delivery<'_>) -> bool {
    delivery
        .chat_id
        .is_some_and(|id| same_id(id, &initiative.occurrence.chat_id))
        && same_id(delivery.agent_id, &initiative.delivery_agent_id)
        && same_space(delivery.space_id, &initiative.delivery_space_id)
}

fn render_findings(
    initiative: &HintInitiative,
    profile: SystemHintProfile,
) -> Result<String, PromptCatalogError> {
    let occurrence = &initiative.occurrence;
    let prepared = preparation_findings(initiative.preparations.as_ref());
    let mut findings: Vec<_> = prepared
        .iter()
        .filter(|finding| {
            finding
                .intent_ids
                .iter()
                .any(|id| uuid_key(id).is_some() && contains_id(&occurrence.intent_ids, id))
        })
        .collect();
    findings.sort_by(|a, b| {
        b.observed_at
            .unwrap_or(f64::NEG_INFINITY)
            .total_cmp(&a.observed_at.unwrap_or(f64::NEG_INFINITY))
    });
    Ok(findings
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
        .join("\n\n"))
}

fn render_tasks(tasks: &[HintInitiativeTask]) -> Result<String, PromptCatalogError> {
    Ok(tasks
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
        .join("\n"))
}

struct HistoryOutput<'a> {
    occurrence: &'a HintInitiativeOccurrence,
    messages: Vec<&'a HintInitiativeOutput>,
    latest_at: f64,
}

fn history(
    initiative: &HintInitiative,
    delivery: &Delivery<'_>,
    now: f64,
    profile: SystemHintProfile,
) -> Result<String, PromptCatalogError> {
    let current = &initiative.occurrence;
    let start = current.started_at.unwrap_or(now);
    let mut candidates: Vec<_> = initiative
        .history
        .iter()
        .filter(|previous| precedes(previous, current, delivery, start))
        .filter_map(history_output)
        .collect();
    candidates.sort_by(|a, b| b.latest_at.total_cmp(&a.latest_at));
    let selected = select_outputs(&current.intent_ids, &candidates);
    render_outputs(selected, profile)
}

fn precedes(
    previous: &HintInitiativeOccurrence,
    current: &HintInitiativeOccurrence,
    delivery: &Delivery<'_>,
    start: f64,
) -> bool {
    if previous.started_at.unwrap_or(f64::NEG_INFINITY) >= start {
        return false;
    }
    !same_id(&previous.chat_id, &current.chat_id)
        && same_id(&previous.agent_id, delivery.agent_id)
        && same_space(&previous.space_id, delivery.space_id)
}

fn history_output(previous: &HintInitiativeOccurrence) -> Option<HistoryOutput<'_>> {
    let mut messages: Vec<_> = previous
        .messages
        .iter()
        .filter(|message| {
            is_output(message) && contains_id(&previous.output_message_ids, &message.id)
        })
        .collect();
    messages.sort_by(|a, b| a.at.total_cmp(&b.at));
    let latest_at = messages.last()?.at;
    Some(HistoryOutput {
        occurrence: previous,
        messages,
        latest_at,
    })
}

fn is_output(message: &HintInitiativeOutput) -> bool {
    message.role == HintMessageRole::Assistant
        && !message.is_compaction_summary
        && !message.content.is_empty()
}

fn select_outputs<'a>(
    intent_ids: &[String],
    candidates: &'a [HistoryOutput<'_>],
) -> Vec<&'a HistoryOutput<'a>> {
    let mut intents = intent_ids.to_vec();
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
                .filter(|entry| contains_id(&entry.occurrence.intent_ids, id))
                .take(3)
                .collect()
        })
        .collect();
    let mut selected = vec![];
    let mut seen = HashSet::new();
    for index in 0..3 {
        for history in &per_intent {
            if let Some(entry) = history.get(index)
                && seen.insert(&entry.occurrence.id)
            {
                selected.push(*entry);
            }
        }
    }
    selected
}

fn render_outputs(
    selected: Vec<&HistoryOutput<'_>>,
    profile: SystemHintProfile,
) -> Result<String, PromptCatalogError> {
    let mut remaining: usize = if profile == SystemHintProfile::Small {
        2500
    } else {
        7000
    };
    let allowance = remaining / selected.len().clamp(1, 20);
    let mut sections = vec![];
    for entry in selected {
        if let Some(section) = render_output(entry, allowance.min(remaining))? {
            remaining = remaining.saturating_sub(section.graphemes(true).count() + 2);
            sections.push(section);
        }
    }
    Ok(sections.join("\n\n"))
}

fn render_output(
    entry: &HistoryOutput<'_>,
    allowance: usize,
) -> Result<Option<String>, PromptCatalogError> {
    let header = output_prompt(entry.occurrence, "")?;
    let budget = 2400
        .min(allowance)
        .saturating_sub(header.graphemes(true).count() + 2);
    if budget == 0 {
        return Ok(None);
    }
    let text = entry
        .messages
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
    output_prompt(entry.occurrence, &excerpt).map(Some)
}

fn output_prompt(
    previous: &HintInitiativeOccurrence,
    excerpt: &str,
) -> Result<String, PromptCatalogError> {
    let state = if previous.completed {
        "completed"
    } else {
        "partial"
    };
    prompt(
        "output",
        &[
            ("state", state),
            ("chatID", &previous.chat_id),
            ("excerpt", excerpt),
        ],
    )
}
