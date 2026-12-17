use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

use super::{ConversationBlockKind, ConversationHeadingLevel};

/// Display text uses LF for all Markdown line endings. Saved text stays untouched.
pub(super) fn normalize(text: &str) -> Cow<'_, str> {
    if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

pub(super) fn append_line(body: &mut String, line: &str) {
    if !body.is_empty() {
        body.push('\n');
    }
    body.push_str(line);
}

/// An ASCII opener must end on a character boundary, even before a combining mark.
pub(super) fn starts_with_marker(line: &str, marker: &str) -> bool {
    line.starts_with(marker)
        && line
            .graphemes(true)
            .take(marker.len())
            .eq(marker.graphemes(true))
}

pub(super) fn heading(line: &str) -> Option<(ConversationHeadingLevel, &str)> {
    let rest = line.trim_start_matches('#');
    let level = ConversationHeadingLevel::from_depth(line.len() - rest.len())?;
    if !starts_with_marker(rest, " ") {
        return None;
    }
    let title = rest.trim();
    let prefix = title.trim_end_matches('#');
    let content = if prefix.ends_with(char::is_whitespace) {
        prefix.trim_end()
    } else {
        title
    };
    Some((level, content))
}

pub(super) fn divider(line: &str) -> bool {
    let bytes = line.as_bytes();
    bytes.len() >= 3
        && matches!(bytes[0], b'-' | b'*' | b'_')
        && bytes.iter().all(|b| *b == bytes[0])
}

pub(super) fn list_item(line: &str) -> bool {
    static ORDERED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+\.\s").unwrap());
    starts_with_marker(line, "- ") || starts_with_marker(line, "* ") || ORDERED.is_match(line)
}

pub(super) fn interrupts_list(line: &str) -> bool {
    starts_with_marker(line, "```") || divider(line) || heading(line).is_some()
}

pub(super) fn image_candidate(line: &str) -> bool {
    starts_with_marker(line, "![") || starts_with_marker(line, "[![")
}

pub(super) fn opens_table(line: &str, next: Option<&str>) -> bool {
    starts_with_marker(line, "|") && next.is_some_and(table_follows)
}

fn table_follows(line: &str) -> bool {
    let next = line.trim();
    starts_with_marker(next, "|")
        || (next.contains('-')
            && next
                .chars()
                .all(|c| matches!(c, '-' | ':' | '|') || c.is_whitespace()))
}

pub(super) fn closes_math(line: &str) -> bool {
    line.contains("$$") && line.replace("$", "").trim().is_empty()
}

pub(super) fn image(line: &str) -> Option<ConversationBlockKind> {
    // Permit one balanced pair level in both destinations, including wiki URLs.
    const URL: &str = r"\(((?:\([^()]*\)|[^()])+)\)";
    const ALT: &str = r"(.*?)";
    static PLAIN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r"^!\[{ALT}\]{URL}$")).unwrap());
    static LINKED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r"^\[!\[{ALT}\]{URL}\]{URL}$")).unwrap());
    let pattern = if line.starts_with('[') {
        &*LINKED
    } else {
        &*PLAIN
    };
    let captures = pattern.captures(line)?;
    Some(ConversationBlockKind::Image {
        src: captures[2].to_owned(),
        alt: (!captures[1].is_empty()).then(|| captures[1].to_owned()),
        href: captures.get(3).map(|m| m.as_str().to_owned()),
    })
}
