use icu_normalizer::ComposingNormalizer;
use unicode_segmentation::UnicodeSegmentation;

pub(crate) fn canonical(value: &str) -> String {
    ComposingNormalizer::new_nfc().normalize(value).into_owned()
}

pub(crate) fn words(text: &str) -> Vec<String> {
    let text = canonical(&text.to_lowercase());
    let mut result = Vec::new();
    let mut word = String::new();
    for character in text.graphemes(true) {
        if character
            .chars()
            .next()
            .is_some_and(|value| value.is_alphabetic() || value.is_numeric())
        {
            word.push_str(character);
        } else if !word.is_empty() {
            result.push(std::mem::take(&mut word));
        }
    }
    if !word.is_empty() {
        result.push(word);
    }
    result
}

pub(crate) fn phrase(words: &[String], query: &[String]) -> bool {
    !query.is_empty() && words.windows(query.len()).any(|window| window == query)
}

pub(crate) fn cosine(lhs: &[f64], rhs: &[f64]) -> Option<f64> {
    if lhs.is_empty() || lhs.len() != rhs.len() {
        return None;
    }
    let dot: f64 = lhs.iter().zip(rhs).map(|(a, b)| a * b).sum();
    let norm_a = lhs.iter().map(|v| v * v).sum::<f64>().sqrt();
    let norm_b = rhs.iter().map(|v| v * v).sum::<f64>().sqrt();
    if norm_a == 0.0 || norm_b == 0.0 {
        return None;
    }
    let score = dot / (norm_a * norm_b);
    score.is_finite().then_some(score)
}

pub(crate) fn rank_order(a: f64, id_a: &str, b: f64, id_b: &str) -> std::cmp::Ordering {
    b.total_cmp(&a).then_with(|| id_a.cmp(id_b))
}
