use std::iter::{Enumerate, Peekable};
use std::str::Split;

use super::fence::Fence;
use super::lines::{self, append_line};
use super::{
    ConversationAttributionSource, ConversationBlockKind as Kind, ConversationContentBlock,
};

type Lines<'a> = Peekable<Enumerate<Split<'a, char>>>;

struct Splitter<'a> {
    message_id: &'a str,
    streaming: bool,
    blocks: Vec<ConversationContentBlock>,
    paragraph: String,
    attribution: Option<ConversationAttributionSource>,
}

/// Splits a full assistant reply snapshot, withholding unresolved streaming candidates.
#[uniffi::export]
pub fn conversation_split_content_blocks(
    text: &str,
    message_id: &str,
    is_streaming: bool,
) -> Vec<ConversationContentBlock> {
    let mut splitter = Splitter {
        message_id,
        streaming: is_streaming,
        blocks: Vec::new(),
        paragraph: String::new(),
        attribution: None,
    };
    let text = lines::normalize(text);
    splitter.scan(text.split('\n').enumerate().peekable());
    splitter.blocks
}

impl Splitter<'_> {
    fn scan(&mut self, mut lines: Lines<'_>) {
        while let Some((_, line)) = lines.next() {
            let trimmed = line.trim();
            if self.hold_opener(trimmed, lines.peek().is_none()) {
                break;
            }
            self.consume(line, trimmed, &mut lines);
        }
        self.flush_paragraph();
    }

    fn hold_opener(&self, trimmed: &str, last: bool) -> bool {
        self.streaming && last && !trimmed.is_empty() && "```eigin".starts_with(trimmed)
    }

    fn consume<'a>(&mut self, line: &'a str, trimmed: &str, lines: &mut Lines<'a>) {
        if lines::starts_with_marker(trimmed, "```") {
            self.code(Fence::read(line, lines));
        } else if trimmed == "$$" {
            self.math(lines);
        } else if let Some((level, title)) = lines::heading(trimmed) {
            self.block(Kind::Heading { level }, title);
        } else if lines::opens_table(trimmed, lines.peek().map(|(_, next)| *next)) {
            self.table(line, lines);
        } else if lines::list_item(trimmed) {
            self.list(line, lines);
        } else if lines::divider(trimmed) {
            self.divider();
        } else if lines::image_candidate(trimmed) {
            self.image(line, lines);
        } else {
            self.prose(line, trimmed);
        }
    }

    fn code(&mut self, fence: Fence<'_>) {
        self.flush_paragraph();
        let closed = fence.end_line.is_some();
        let is_eigin = fence.language == Some("eigin");
        let pending_component = is_eigin && !closed;
        if self.streaming && pending_component {
            return;
        }
        if let Some(source) = fence.attribution() {
            self.attribution(source, fence.body);
        } else if !fence.body.is_empty() {
            self.emit(Kind::Code, fence.body, fence.language);
        } else if is_eigin {
            let literal = if closed { "```eigin\n```" } else { "```eigin" };
            self.emit(Kind::Code, literal, None);
        }
    }

    fn math(&mut self, lines: &mut Lines<'_>) {
        self.flush_paragraph();
        let mut body = String::new();
        for (_, line) in lines {
            if lines::closes_math(line) {
                break;
            }
            append_line(&mut body, line);
        }
        if !body.is_empty() {
            self.emit(Kind::Math, body, None);
        }
    }

    fn block(&mut self, kind: Kind, text: impl Into<String>) {
        self.flush_paragraph();
        self.emit(kind, text, None);
    }

    fn table(&mut self, first: &str, lines: &mut Lines<'_>) {
        let mut rows = first.to_owned();
        while let Some((_, row)) =
            lines.next_if(|(_, row)| lines::starts_with_marker(row.trim(), "|"))
        {
            append_line(&mut rows, row);
        }
        self.block(Kind::Table, rows);
    }

    fn list(&mut self, first: &str, lines: &mut Lines<'_>) {
        self.flush_paragraph();
        let mut body = first.to_owned();
        while let Some(&(_, line)) = lines.peek() {
            let trimmed = line.trim();
            if lines::interrupts_list(trimmed) {
                break;
            }
            lines.next();
            if trimmed.is_empty() || self.hold_opener(trimmed, lines.peek().is_none()) {
                break;
            }
            if !lines::list_item(trimmed) && !line.starts_with(char::is_whitespace) {
                // The first unindented continuation becomes prose, even if it looks like an image.
                append_line(&mut self.paragraph, line);
                break;
            }
            append_line(&mut body, line);
        }
        self.emit(Kind::List, body, None);
    }

    fn divider(&mut self) {
        self.flush_paragraph();
        if !self.blocks.last().is_some_and(|b| b.kind == Kind::Divider) {
            self.emit(Kind::Divider, "", None);
        }
    }

    fn image(&mut self, line: &str, lines: &Lines<'_>) {
        self.flush_paragraph();
        if let Some(kind) = lines::image(line.trim()) {
            self.emit(kind, "", None);
        } else if !self.streaming || self.has_visible_next_line(lines) {
            append_line(&mut self.paragraph, line);
        }
    }

    fn prose(&mut self, line: &str, trimmed: &str) {
        if !trimmed.is_empty() {
            append_line(&mut self.paragraph, line);
            return;
        }
        let body = &self.paragraph;
        let multiline = !body.trim().is_empty() && body.contains('\n');
        if body.ends_with("\n\n") || multiline {
            self.flush_paragraph();
        } else {
            self.paragraph.push('\n');
        }
    }

    fn attribution(&mut self, source: ConversationAttributionSource, payload: String) {
        if self.attribution != Some(source) {
            self.attribution = Some(source);
            self.emit(Kind::Eigin { source }, payload, None);
        }
    }

    // A held fence prefix does not yet disprove a partial image.
    fn has_visible_next_line(&self, lines: &Lines<'_>) -> bool {
        let mut lookahead = lines.clone();
        let Some((_, next)) = lookahead.next() else {
            return false;
        };
        !self.hold_opener(next.trim(), lookahead.peek().is_none())
    }

    fn flush_paragraph(&mut self) {
        let body = std::mem::take(&mut self.paragraph);
        if !body.trim().is_empty() {
            self.emit(Kind::Paragraph, body, None);
        }
    }

    fn emit(&mut self, kind: Kind, text: impl Into<String>, language: Option<&str>) {
        self.blocks.push(ConversationContentBlock {
            id: self.next_block_id(),
            kind,
            text: text.into(),
            language: language.map(str::to_owned),
        });
    }

    fn next_block_id(&self) -> String {
        format!("{}-block-{}", self.message_id, self.blocks.len())
    }
}
