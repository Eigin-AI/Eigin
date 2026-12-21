use super::{
    RetrievalEmbedding, SkillCandidate, SkillMatch, SkillQueryPart, SkillRanking,
    lexical::{self, LexicalMatch},
};
use crate::text::retrieval::{cosine, rank_order};

fn combined_score(lexical: Option<LexicalMatch>, semantic: Option<f64>) -> Option<f64> {
    if semantic.is_none() && !matches!(lexical, Some(LexicalMatch::ExactIdentity)) {
        return None;
    }
    let lexical_score: f64 = match lexical {
        Some(LexicalMatch::ExactIdentity) => 1.0,
        Some(LexicalMatch::NamePrefix) => 0.6,
        Some(LexicalMatch::BodyPrefix) => 0.5,
        None => 0.0,
    };
    Some(lexical_score.max(semantic.unwrap_or_default()))
}

fn best_similarity(parts: &[SkillQueryPart], descriptor: &RetrievalEmbedding) -> Option<f64> {
    parts
        .iter()
        .filter_map(|part| part.embedding.as_ref())
        .filter(|query| query.embedding_space == descriptor.embedding_space)
        .filter_map(|query| cosine(&query.values, &descriptor.values))
        .max_by(f64::total_cmp)
}

/// Ranks one eligible batch. Only exact identities qualify without comparable vectors.
#[uniffi::export]
pub fn rank_skills(
    mut parts: Vec<SkillQueryPart>,
    candidates: Vec<SkillCandidate>,
    threshold: f64,
    limit: u64,
) -> SkillRanking {
    parts.retain(|part| !part.text.is_empty());
    if parts.is_empty() {
        return SkillRanking::Unavailable;
    }
    let tokens: Vec<_> = parts.iter().map(|p| lexical::tokens(&p.text)).collect();
    let mut hits = Vec::new();
    let mut searched = candidates.is_empty();
    for skill in candidates {
        let semantic = skill
            .embedding
            .as_ref()
            .and_then(|descriptor| best_similarity(&parts, descriptor));
        searched |= semantic.is_some();
        let lexical = lexical::best_match(&tokens, &skill);
        if let Some(score) = combined_score(lexical, semantic).filter(|score| *score >= threshold) {
            hits.push(SkillMatch {
                id: skill.id,
                score,
            });
        }
    }
    if !searched && hits.is_empty() {
        return SkillRanking::Unavailable;
    }
    hits.sort_by(|a, b| rank_order(a.score, &a.id, b.score, &b.id));
    hits.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    SkillRanking::Matches { hits }
}
