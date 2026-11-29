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
    let mut candidates = vec![];
    for schema in snapshot.workspace.list_schemas() {
        for id in snapshot.workspace.list_entities(schema.clone()) {
            if let Some(entity) = snapshot.workspace.get_entity(
                schema.clone(),
                id.strip_prefix(&format!("{schema}."))
                    .unwrap_or(&id)
                    .to_owned(),
            ) {
                let memory = metadata
                    .get(&canonical(&qualified_id(&entity)))
                    .map(|memory| (*memory).clone());
                candidates.push(KnowledgeSearchCandidate { entity, memory });
            }
        }
    }
    let query_tokens = mention_tokens(query);
    let mut best = HashMap::new();
    for candidate in &candidates {
        let entity = &candidate.entity;
        if !["actor", "thing", "fact"].contains(&entity.entity_type.as_str())
            || candidate
                .memory
                .as_ref()
                .is_some_and(|memory| memory.expired)
        {
            continue;
        }
        let mut surface = short_id(entity).to_owned();
        for field in &entity.fields {
            if ["name", "claim", "content"].contains(&field.name.as_str())
                && let KnowledgeFieldValue::String { value } = &field.value
            {
                surface.push(' ');
                surface.push_str(value);
            }
        }
        let tokens = mention_tokens(&surface.replace(['_', '-'], " "));
        if tokens.is_empty() {
            continue;
        }
        let overlap = tokens.intersection(&query_tokens).count();
        if overlap == 0 {
            continue;
        }
        let score = overlap as f64 / tokens.len() as f64;
        let id = qualified_id(entity);
        best.insert(
            canonical(&id),
            KnowledgeSearchResult {
                entity: entity.clone(),
                qualified_id: id,
                source_id: None,
                chat_id: None,
                score,
                relevance: score,
            },
        );
    }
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
            if canonical(&related_id) != canonical(&id)
                && !expired.contains(&canonical(&related_id))
                && seen.insert(canonical(&related_id))
            {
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
