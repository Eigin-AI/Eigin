//! Binary normalized character and word features shared by training and inference.

/// Number of weights in the selected model.
pub const DIM: usize = 1 << 19;
const WIDTH: usize = 128;

/// Sorted active hash indices and their shared normalization factor.
pub struct Features(pub Vec<usize>, pub f32);

impl Features {
    /// Combine character 3–5-grams with word unigrams and adjacent pairs.
    pub fn extract(chars: &[char]) -> Self {
        let mut ids = Vec::new();
        for start in 0..chars.len() {
            let mut hash = 2166136261u32;
            for (i, c) in chars[start..].iter().take(5).enumerate() {
                hash = (hash ^ (*c as u32)).wrapping_mul(16777619);
                if i >= 2 {
                    ids.push(hash as usize & (DIM - 1));
                }
            }
        }
        add_words(chars, DIM - 1, &mut ids);
        ids.sort_unstable();
        ids.dedup();
        let norm = 1.0 / (ids.len().max(1) as f32).sqrt();
        Self(ids, norm)
    }
}

fn add_words(chars: &[char], mask: usize, ids: &mut Vec<usize>) {
    // Distinct seeds keep short words from systematically aliasing character features.
    let mut previous: Option<u32> = None;
    for word in chars
        .split(|c| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        let hash = word
            .iter()
            .fold(0x9e3779b9u32, |h, c| (h ^ *c as u32).wrapping_mul(16777619));
        ids.push(hash as usize & mask);
        if let Some(first) = previous {
            let bigram = (first.rotate_left(13) ^ hash ^ 0x85ebca6b).wrapping_mul(16777619);
            ids.push(bigram as usize & mask);
        }
        previous = Some(hash);
    }
}

/// Strongest complete window, indexed in lowercased Unicode scalars.
#[derive(Debug, PartialEq)]
pub(crate) struct Window {
    pub score: f32,
    pub range: std::ops::Range<usize>,
}

pub(super) fn score_windows(
    text: &str,
    expired: impl Fn() -> bool,
    logit: impl Fn(&[char]) -> f32,
) -> Option<Window> {
    if expired() || !crate::canonical::readable_unit(text) {
        return None;
    }
    let chars: Vec<_> = text.to_lowercase().chars().collect();
    let mut best = Window {
        score: f32::NEG_INFINITY,
        range: 0..0,
    };
    for start in (0..=chars.len()).step_by(WIDTH / 2) {
        if expired() {
            return None;
        }
        let end = (start + WIDTH).min(chars.len());
        let score = logit(&chars[start..end]);
        if !score.is_finite() {
            return None;
        }
        if score > best.score {
            best = Window {
                score,
                range: start..end,
            };
        }
        if end == chars.len() {
            break;
        }
    }
    (!expired()).then_some(best)
}

/// Resolve lowercase scalar offsets back to the contributing canonical bytes.
pub(crate) fn canonical_range(
    text: &str,
    range: std::ops::Range<usize>,
) -> Option<std::ops::Range<usize>> {
    if text.is_ascii() {
        return Some(range);
    }
    let mut lower = text
        .char_indices()
        .flat_map(|(offset, c)| c.to_lowercase().map(move |_| offset..offset + c.len_utf8()))
        .skip(range.start)
        .take(range.len());
    let first = lower.next()?;
    Some(first.start..lower.last().unwrap_or(first).end)
}

#[cfg(test)]
mod window_tests {
    use super::*;

    #[test]
    fn half_stride_catches_a_cross_boundary_pattern_in_unicode_text() {
        let width = WIDTH;
        let text = format!("{}ÅB{}", "ø".repeat(width - 1), "界".repeat(width));
        let best = score_windows(
            &text,
            || false,
            |chars| {
                assert!(chars.len() <= width);
                if chars.windows(2).any(|p| p == ['å', 'b']) {
                    1.
                } else {
                    -1.
                }
            },
        );
        assert_eq!(
            best,
            Some(Window {
                score: 1.,
                range: 64..192
            })
        );
    }

    #[test]
    fn expiry_discards_an_earlier_score_and_checks_the_final_window() {
        use std::cell::Cell;

        let scored = Cell::new(false);
        let result = score_windows(
            &"a".repeat(256),
            || scored.get(),
            |_| {
                scored.set(true);
                -9.
            },
        );
        assert!(scored.get());
        assert_eq!(result, None);
    }

    #[test]
    fn invalid_lengths_or_incomplete_tails_produce_no_score() {
        assert_eq!(score_windows(" ", || false, |_| 1.), None);
        assert_eq!(score_windows(&"x".repeat(131073), || false, |_| 1.), None);
        let text = format!("{}!", "x".repeat(128));
        assert_eq!(
            score_windows(
                &text,
                || false,
                |chars| {
                    if chars.ends_with(&['!']) {
                        f32::NAN
                    } else {
                        1.
                    }
                }
            ),
            None
        );
    }
    #[test]
    fn expanded_lowercase_scalars_keep_the_contributing_character() {
        assert_eq!(canonical_range("øİx", 2..3), Some(2..4));
        assert_eq!(canonical_range("øİx", 3..4), Some(4..5));
    }
}
