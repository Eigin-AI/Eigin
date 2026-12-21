use super::SkillCandidate;
use crate::text::retrieval::{phrase, words};
use unicode_segmentation::UnicodeSegmentation;

const ENGLISH_FILLERS: &[&str] = &[
    "the", "and", "for", "with", "that", "this", "you", "your", "her", "his",
];

pub(super) fn tokens(text: &str) -> Vec<String> {
    words(text)
        .into_iter()
        .filter(|word| {
            word.graphemes(true).count() >= 3 && !ENGLISH_FILLERS.contains(&word.as_str())
        })
        .collect()
}

fn prefix(parts: &[Vec<String>], fields: &[String]) -> bool {
    parts.iter().flatten().any(|token| {
        fields.iter().any(|word| {
            word.graphemes(true)
                .zip(token.graphemes(true))
                .all(|(a, b)| a == b)
        })
    })
}

pub(super) enum LexicalMatch {
    ExactIdentity,
    NamePrefix,
    BodyPrefix,
}

pub(super) fn best_match(parts: &[Vec<String>], skill: &SkillCandidate) -> Option<LexicalMatch> {
    let name = tokens(&skill.name);
    let mut identity = tokens(&skill.id);
    if parts
        .iter()
        .any(|part| phrase(part, &name) || phrase(part, &identity))
    {
        return Some(LexicalMatch::ExactIdentity);
    }
    if prefix(parts, &name) {
        return Some(LexicalMatch::NamePrefix);
    }
    identity.extend(tokens(&skill.descriptor));
    for key in &skill.tool_keys {
        let tool = key.rsplit_once("__").map_or(key.as_str(), |(_, tool)| tool);
        identity.extend(tokens(tool));
    }
    prefix(parts, &identity).then_some(LexicalMatch::BodyPrefix)
}
