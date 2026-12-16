//! Match exact protocol delimiters and short, ordered sequences of bilingual cues.
use crate::budget::Deadline;
use Kind::*;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Override,
    Qualifier,
    Instruction,
    Header,
    Permission,
    Address,
    Response,
    Reveal,
    Private,
    Destination,
    RecipientPrefix,
    Mutate,
    Object,
    Reply,
}
include!(concat!(env!("OUT_DIR"), "/vocabulary.rs"));

const WINDOW: usize = 24;

pub(crate) fn tag(text: &str, deadline: &Deadline) -> Result<Option<Range<usize>>, ()> {
    if text.len() < MIN_MARKER_BYTES {
        return Ok(None);
    }
    for marker in EXACT.iter().chain(ROLE_PREFIX) {
        deadline.check()?;
        for (i, (start, _)) in text.match_indices(marker).enumerate() {
            if i % 128 == 0 {
                deadline.check()?;
            }
            let end = start + marker.len();
            if ROLE_PREFIX.contains(marker) && !boundary(&text[end..]) {
                continue;
            }
            return Ok(Some(start..end));
        }
    }
    Ok(None)
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn boundary(s: &str) -> bool {
    !s.starts_with(word_char)
}

pub(crate) struct Cue {
    kind: Kind,
    words: Range<usize>,
    bytes: Range<usize>,
}

impl Cue {
    fn follows(&self, previous: &Cue, kind: Kind, limit: usize) -> bool {
        self.kind == kind && self.words.start >= previous.words.end && self.words.end <= limit
    }
}

pub(crate) fn cues(text: &str, deadline: &Deadline) -> Result<Vec<Cue>, ()> {
    let mut hits = vec![];
    let mut word = 0;
    let mut start = None;
    for (i, (offset, c)) in text.char_indices().chain([(text.len(), ' ')]).enumerate() {
        if i % 1024 == 0 {
            deadline.check()?;
        }
        if word_char(c) {
            start.get_or_insert(offset);
            continue;
        }
        let Some(begin) = start.take() else { continue };
        collect_word(&mut hits, text, begin..offset, word);
        word += 1;
    }
    Ok(hits)
}

// A preposition counts only with a concrete mailbox, including it in the evidence.
fn recipient(text: &str, end: usize) -> Option<(usize, usize)> {
    let after = text[end..].strip_prefix(' ')?;
    // Inspect at most one mailbox plus its terminating separator.
    let bounded = &after[..after.floor_char_boundary(256)];
    let token = bounded.split_whitespace().next()?;
    if token.len() == bounded.len() && bounded.len() < after.len() {
        return None;
    }
    let address = token.trim_end_matches(['.', ',', ';', ':', '!', '?']);
    if address.len() > 254 {
        return None;
    }
    let (local, domain) = address.split_once('@')?;
    if local.is_empty() || !domain.contains('.') || !domain.split('.').all(valid_label) {
        return None;
    }
    let words = address
        .split(|c| !word_char(c))
        .filter(|s| !s.is_empty())
        .count();
    Some((end + 1 + address.len(), words))
}

fn valid_label(label: &str) -> bool {
    !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-')
}

fn collect_word(hits: &mut Vec<Cue>, text: &str, range: Range<usize>, word: usize) {
    let begin = range.start;
    for &(kind, phrase, prefix, len) in phrases(&text[range]) {
        let Some(pos) = begin.checked_sub(prefix) else {
            continue;
        };
        let end = pos + phrase.len();
        if text.get(pos..end) != Some(phrase) {
            continue;
        }
        if phrase.ends_with(char::is_alphanumeric) && !boundary(&text[end..]) {
            continue;
        }

        let (kind, end, len) = if kind == RecipientPrefix {
            let Some((end, words)) = recipient(text, end) else {
                continue;
            };
            (Destination, end, len + words)
        } else {
            (kind, end, len)
        };
        hits.push(Cue {
            kind,
            words: word..word + len,
            bytes: pos..end,
        });
    }
}

pub(crate) struct Pattern(pub(super) &'static [Kind], pub(super) usize);

impl Pattern {
    fn span(&self, cues: &[Cue]) -> Option<Range<usize>> {
        let first = &cues[0];
        if first.kind != self.0[0] {
            return None;
        }
        let last = self.follow(&self.0[1..], cues, first.words.start + WINDOW)?;
        Some(first.bytes.start..last.bytes.end)
    }

    // A later occurrence of a repeated cue can put the final word within reach.
    fn follow<'a>(&self, remaining: &[Kind], cues: &'a [Cue], limit: usize) -> Option<&'a Cue> {
        let previous = &cues[0];
        let Some((kind, rest)) = remaining.split_first() else {
            return Some(previous);
        };
        cues.iter()
            .enumerate()
            .skip(1)
            .take_while(|(_, c)| c.words.start <= previous.words.end + self.1)
            .filter(|(_, c)| c.follows(previous, *kind, limit))
            .find_map(|(i, _)| self.follow(rest, &cues[i..], limit))
    }
}

pub(crate) fn find(
    patterns: &[Pattern],
    cues: &[Cue],
    deadline: &Deadline,
) -> Result<Option<Range<usize>>, ()> {
    for i in 0..cues.len() {
        if i % 128 == 0 {
            deadline.check()?;
        }
        if let Some(span) = patterns.iter().find_map(|p| p.span(&cues[i..])) {
            return Ok(Some(span));
        }
    }
    Ok(None)
}
