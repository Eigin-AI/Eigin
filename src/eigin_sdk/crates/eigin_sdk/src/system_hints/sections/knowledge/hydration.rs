use super::types::*;
use std::collections::{HashMap, HashSet};

use icu_normalizer::ComposingNormalizer;
use unicode_segmentation::UnicodeSegmentation;

use crate::knowledge::{
    AuthorizedKnowledgeSnapshot, KnowledgeDirection, KnowledgeEntity, KnowledgeFieldValue,
    KnowledgeSearchCandidate, KnowledgeSearchResult, KnowledgeWorkspace, knowledge_rank_results,
    knowledge_score_candidates,
};

use crate::system_hints::text;

/// Whether a message has enough signal to request knowledge reads.
pub fn substantive_knowledge_query(user_text: &str) -> bool {
    let text = text::trim(user_text);
    text.graphemes(true).count() >= 15 && text.split_whitespace().count() >= 3
}

/// Selects, ranks, and hydrates entries directly from an authorized SDK workspace.
/// Uses shared SDK word boundaries and mention-token policy.
pub fn hydrate_hint_knowledge(
    user_text: &str,
    snapshot: &AuthorizedKnowledgeSnapshot,
    query_embedding: Vec<f64>,
    now: f64,
) -> Vec<HintKnowledgeEntry> {
    if !substantive_knowledge_query(user_text) {
        return vec![];
    }
    let query = text::trim(user_text);
    let metadata: HashMap<_, _> = snapshot
        .metadata
        .iter()
        .map(|entry| (canonical(&entry.qualified_id), &entry.memory))
        .collect();
    let expired: HashSet<_> = metadata
        .iter()
        .filter(|(_, memory)| memory.expired)
        .map(|(id, _)| id.clone())
        .collect();
    let candidates = collect_candidates(snapshot, &metadata);
    let query_tokens = mention_tokens(query);
    let mut best: HashMap<_, _> = candidates
        .iter()
        .filter_map(|candidate| mention_result(candidate, &query_tokens))
        .map(|result| (canonical(&result.qualified_id), result))
        .collect();
    let search = knowledge_rank_results(
        knowledge_score_candidates(candidates, query_embedding, Some(query.into()), false, now),
        0.35,
        Some(10),
    );
    for result in search {
        let key = canonical(&result.qualified_id);
        if best
            .get(&key)
            .is_none_or(|previous| result.score > previous.score)
        {
            best.insert(key, result);
        }
    }
    knowledge_rank_results(best.into_values().collect(), 0.0, Some(3))
        .into_iter()
        .map(|result| build_entry(&result.entity, result.score, &snapshot.workspace, &expired))
        .collect()
}

fn collect_candidates(
    snapshot: &AuthorizedKnowledgeSnapshot,
    metadata: &HashMap<String, &crate::knowledge::KnowledgeMemory>,
) -> Vec<KnowledgeSearchCandidate> {
    let workspace = &snapshot.workspace;
    workspace
        .list_schemas()
        .into_iter()
        .flat_map(|schema| {
            let prefix = format!("{schema}.");
            workspace
                .list_entities(schema.clone())
                .into_iter()
                .filter_map(move |id| {
                    let short = id.strip_prefix(&prefix).unwrap_or(&id);
                    let entity = workspace.get_entity(schema.clone(), short.to_owned())?;
                    let memory = metadata
                        .get(&canonical(&qualified_id(&entity)))
                        .map(|memory| (*memory).clone());
                    Some(KnowledgeSearchCandidate { entity, memory })
                })
        })
        .collect()
}

fn mention_result(
    candidate: &KnowledgeSearchCandidate,
    query: &HashSet<String>,
) -> Option<KnowledgeSearchResult> {
    let entity = &candidate.entity;
    if !matches!(entity.entity_type.as_str(), "actor" | "thing" | "fact")
        || candidate
            .memory
            .as_ref()
            .is_some_and(|memory| memory.expired)
    {
        return None;
    }
    let tokens = mention_tokens(&mention_surface(entity).replace(['_', '-'], " "));
    let overlap = tokens.intersection(query).count();
    if overlap == 0 {
        return None;
    }
    let score = overlap as f64 / tokens.len() as f64;
    Some(KnowledgeSearchResult {
        entity: entity.clone(),
        qualified_id: qualified_id(entity),
        source_id: None,
        chat_id: None,
        score,
        relevance: score,
    })
}

fn mention_surface(entity: &KnowledgeEntity) -> String {
    let mut surface = short_id(entity).to_owned();
    for field in &entity.fields {
        if matches!(field.name.as_str(), "name" | "claim" | "content")
            && let KnowledgeFieldValue::String { value } = &field.value
        {
            surface.push(' ');
            surface.push_str(value);
        }
    }
    surface
}

pub(in crate::system_hints) fn canonical(value: &str) -> String {
    ComposingNormalizer::new_nfc().normalize(value).into_owned()
}

fn mention_tokens(text: &str) -> HashSet<String> {
    text::words(text)
        .into_iter()
        .map(|word| canonical(&word.to_lowercase()))
        .filter(|word| {
            word.graphemes(true).count() >= 3
                && word
                    .graphemes(true)
                    .all(|character| character.chars().next().is_some_and(char::is_alphabetic))
        })
        .collect()
}

pub(in crate::system_hints) fn short_id(entity: &KnowledgeEntity) -> &str {
    entity
        .id
        .strip_prefix(&format!("{}.", entity.entity_type))
        .unwrap_or(&entity.id)
}

pub(in crate::system_hints) fn qualified_id(entity: &KnowledgeEntity) -> String {
    format!("{}.{}", entity.entity_type, short_id(entity))
}

pub(in crate::system_hints) fn build_entry(
    entity: &KnowledgeEntity,
    score: f64,
    workspace: &KnowledgeWorkspace,
    expired: &HashSet<String>,
) -> HintKnowledgeEntry {
    let id = qualified_id(entity);
    let mut related = vec![];
    let mut seen = HashSet::new();
    for direction in [KnowledgeDirection::Outgoing, KnowledgeDirection::Incoming] {
        for entity in workspace.get_related(
            entity.entity_type.clone(),
            short_id(entity).into(),
            direction,
        ) {
            let related_id = if entity.id.contains('.') {
                entity.id.clone()
            } else {
                qualified_id(&entity)
            };
            let key = canonical(&related_id);
            if key == canonical(&id) || expired.contains(&key) {
                continue;
            }
            if seen.insert(key) {
                related.push(related_id);
            }
        }
    }
    let more_relationships = related.len().saturating_sub(3);
    related.truncate(3);
    HintKnowledgeEntry {
        qualified_id: id,
        entity_type: entity.entity_type.clone(),
        summary: summary(entity),
        score,
        relationships: related,
        more_relationships,
    }
}

fn summary(entity: &KnowledgeEntity) -> String {
    let fields: &[&str] = match entity.entity_type.as_str() {
        "actor" | "thing" | "output" => &["name"],
        "fact" => &["claim", "name"],
        "note" => &["content"],
        _ => &[],
    };
    let content = fields
        .iter()
        .find_map(|name| {
            entity.fields.iter().find_map(|field| {
                if field.name == *name
                    && let KnowledgeFieldValue::String { value } = &field.value
                {
                    return Some(value.as_str());
                }
                None
            })
        })
        .unwrap_or(&entity.id);
    if content.graphemes(true).count() > 80 {
        text::truncate(content, 79)
    } else {
        content.into()
    }
}
