use std::collections::HashMap;

use icu_normalizer::{ComposingNormalizer, DecomposingNormalizer};
use icu_properties::{
    CodePointMapData, CodePointSetData,
    props::{Diacritic, GeneralCategory},
};
use unicode_segmentation::UnicodeSegmentation;

use crate::prompts::catalog::PromptCatalogError;
use crate::system_hints::{SystemHintInteractionMode, render};

/// A canonical vocabulary word and its known transcription aliases.
#[derive(Clone, Debug, serde::Deserialize, uniffi::Record)]
pub struct HintVocabularyEntry {
    pub word: String,
    pub aliases: Vec<String>,
}

/// A transcript window and its selected vocabulary correction.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct HintVocabularyMatch {
    pub said: String,
    pub suggestion: String,
    pub is_known_alias: bool,
}

/// Matches aliases before fuzzy words and returns at most three suggestions.
pub fn match_hint_vocabulary(
    transcript: &str,
    vocabulary: &[HintVocabularyEntry],
) -> Vec<HintVocabularyMatch> {
    let tokens: Vec<_> = transcript
        .split_whitespace()
        .filter_map(|raw| {
            let norm = normalized(raw);
            (!norm.is_empty()).then_some((raw, norm))
        })
        .collect();
    if tokens.is_empty() {
        return vec![];
    }
    let mut best: HashMap<String, HintVocabularyMatch> = HashMap::new();
    for entry in vocabulary {
        let Some(found) = best_match(&tokens, entry) else {
            continue;
        };
        let key = canonical(&entry.word);
        match best.get_mut(&key) {
            Some(current) if found.is_known_alias && !current.is_known_alias => *current = found,
            None => {
                best.insert(key, found);
            }
            _ => {}
        }
    }
    let mut matches: Vec<_> = best.into_values().collect();
    matches.sort_by(|a, b| {
        b.is_known_alias
            .cmp(&a.is_known_alias)
            .then_with(|| {
                a.said
                    .graphemes(true)
                    .count()
                    .cmp(&b.said.graphemes(true).count())
            })
            .then_with(|| canonical(&a.said).cmp(&canonical(&b.said)))
            .then_with(|| canonical(&a.suggestion).cmp(&canonical(&b.suggestion)))
    });
    matches.truncate(3);
    matches
}

/// Renders vocabulary suggestions for spoken modes with a user transcript.
pub fn vocabulary_hint(
    transcript: Option<&str>,
    vocabulary: &[HintVocabularyEntry],
    mode: SystemHintInteractionMode,
) -> Result<Option<String>, PromptCatalogError> {
    if mode == SystemHintInteractionMode::Text {
        return Ok(None);
    }
    let Some(transcript) = transcript else {
        return Ok(None);
    };
    let matches = match_hint_vocabulary(transcript, vocabulary);
    if matches.is_empty() {
        return Ok(None);
    }
    let mut lines = vec![render("vocabulary", &[])?];
    lines.extend(matches.into_iter().map(|found| {
        format!(
            "- {} → {}{}",
            found.said,
            found.suggestion,
            if found.is_known_alias { "" } else { "?" }
        )
    }));
    Ok(Some(lines.join("\n")))
}

fn canonical(text: &str) -> String {
    ComposingNormalizer::new_nfc().normalize(text).into_owned()
}

fn normalized(text: &str) -> String {
    let categories = CodePointMapData::<GeneralCategory>::new();
    let decomposed = DecomposingNormalizer::new_nfd().normalize(text);
    let folded: String = decomposed
        .chars()
        .filter(|c| {
            !(categories.get(*c) == GeneralCategory::NonspacingMark
                && CodePointSetData::new::<Diacritic>().contains(*c))
        })
        .collect::<String>()
        .to_lowercase();
    canonical(folded.trim_matches(|c: char| {
        matches!(
            categories.get(c),
            GeneralCategory::ConnectorPunctuation
                | GeneralCategory::DashPunctuation
                | GeneralCategory::OpenPunctuation
                | GeneralCategory::ClosePunctuation
                | GeneralCategory::InitialPunctuation
                | GeneralCategory::FinalPunctuation
                | GeneralCategory::OtherPunctuation
        ) || c == '\t'
            || c == '\u{200b}'
            || categories.get(c) == GeneralCategory::SpaceSeparator
    }))
}

fn best_match(
    tokens: &[(&str, String)],
    entry: &HintVocabularyEntry,
) -> Option<HintVocabularyMatch> {
    if let Some(said) = alias_match(tokens, &entry.aliases) {
        return Some(HintVocabularyMatch {
            said,
            suggestion: entry.word.clone(),
            is_known_alias: true,
        });
    }
    fuzzy_match(tokens, &entry.word).map(|said| HintVocabularyMatch {
        said,
        suggestion: entry.word.clone(),
        is_known_alias: false,
    })
}

fn alias_match(tokens: &[(&str, String)], aliases: &[String]) -> Option<String> {
    aliases.iter().find_map(|alias| {
        let norm = normalized(alias);
        windows(tokens, word_count(&norm)).find_map(|(raw, window)| (window == norm).then_some(raw))
    })
}

fn word_count(value: &str) -> usize {
    value.split(' ').filter(|s| !s.is_empty()).count().max(1)
}

fn fuzzy_match(tokens: &[(&str, String)], word: &str) -> Option<String> {
    let candidate = normalized(word);
    let no_space = candidate.replace(' ', "");
    let budget = match no_space.graphemes(true).count() {
        0..4 => 0,
        4..7 => 1,
        _ => 2,
    };
    (1..=tokens.len().min(word_count(word) + 3))
        .flat_map(|length| {
            let (candidate, no_space) = (&candidate, &no_space);
            windows(tokens, length).filter_map(move |(raw, norm)| {
                let distance = if length > 1 && norm.replace(' ', "") == *no_space {
                    0
                } else {
                    levenshtein(&norm, candidate)
                };
                ((distance > 0 || length > 1) && distance <= budget).then_some((raw, distance))
            })
        })
        .min_by_key(|(_, distance)| *distance)
        .map(|(raw, _)| raw)
}

fn windows<'a>(
    tokens: &'a [(&str, String)],
    count: usize,
) -> impl Iterator<Item = (String, String)> + 'a {
    tokens.windows(count).map(|slice| {
        (
            slice
                .iter()
                .map(|(raw, _)| *raw)
                .collect::<Vec<_>>()
                .join(" "),
            slice
                .iter()
                .map(|(_, norm)| norm.as_str())
                .collect::<Vec<_>>()
                .join(" "),
        )
    })
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a = canonical(a);
    let b = canonical(b);
    let rhs: Vec<_> = b.graphemes(true).collect();
    let mut previous: Vec<_> = (0..=rhs.len()).collect();
    for (i, lhs) in a.graphemes(true).enumerate() {
        let mut current = vec![i + 1];
        for (j, right) in rhs.iter().enumerate() {
            current.push(
                (current[j] + 1)
                    .min(previous[j + 1] + 1)
                    .min(previous[j] + usize::from(lhs != *right)),
            );
        }
        previous = current;
    }
    previous[rhs.len()]
}
