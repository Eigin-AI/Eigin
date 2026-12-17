use super::lines::{append_line, normalize, starts_with_marker};
use super::{ConversationAttributionMarker, ConversationAttributionSource};

pub(super) struct Fence<'a> {
    pub language: Option<&'a str>,
    pub body: String,
    pub end_line: Option<usize>,
}

impl<'a> Fence<'a> {
    /// Consumes the body after a backtick opener, leaving the next line for the caller.
    pub fn read(line: &'a str, lines: &mut impl Iterator<Item = (usize, &'a str)>) -> Self {
        let opener = line.trim();
        let label = opener.trim_start_matches('`');
        let width = opener.len() - label.len();
        let indent = line.len() - line.trim_start_matches(' ').len();
        let language = label.trim();
        let mut body = String::new();
        let mut end_line = None;
        for (index, row) in lines {
            let trimmed = row.trim();
            if trimmed.len() >= width && trimmed.bytes().all(|b| b == b'`') {
                end_line = Some(index + 1);
                break;
            }
            let spaces = row.len() - row.trim_start_matches(' ').len();
            append_line(&mut body, &row[indent.min(spaces)..]);
        }
        Self {
            language: (!language.is_empty()).then_some(language),
            body,
            end_line,
        }
    }

    pub fn attribution(&self) -> Option<ConversationAttributionSource> {
        if self.language != Some("eigin") || self.end_line.is_none() {
            return None;
        }
        super::attribution::parse(&self.body)
    }
}

/// Finds all supported attribution fences, including duplicates, in source order.
#[uniffi::export]
pub fn conversation_attribution_markers(text: &str) -> Vec<ConversationAttributionMarker> {
    let text = normalize(text);
    let mut lines = text.split('\n').enumerate();
    let mut markers = Vec::new();
    while let Some((start_line, line)) = lines.next() {
        if !starts_with_marker(line.trim(), "```") {
            continue;
        }
        let fence = Fence::read(line, &mut lines);
        if let (Some(source), Some(end_line)) = (fence.attribution(), fence.end_line) {
            markers.push(ConversationAttributionMarker {
                source,
                start_line: start_line as u64,
                end_line: end_line as u64,
            });
        }
    }
    markers
}
