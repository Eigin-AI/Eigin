use ego_tree::{NodeId, iter::Edge};
use scraper::{ElementRef, Node};
use std::collections::HashMap;
use url::Url;

#[derive(Default)]
pub(super) struct Renderer {
    pub(super) chunks: HashMap<NodeId, RenderedChunk>,
    pub(super) base: Option<Url>,
}

pub(super) fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn ticks(text: &str, min: usize) -> String {
    let run = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(min.max(run + 1))
}

impl Renderer {
    pub(super) fn resolve(&self, raw: &str) -> Option<String> {
        let s = raw.trim();
        if s.is_empty() || s.to_ascii_lowercase().starts_with("javascript:") {
            return None;
        };
        Some(
            self.base
                .as_ref()
                .and_then(|u| {
                    u.join(
                        &s.replace('\n', "%0A")
                            .replace('\r', "%0D")
                            .replace('\t', "%09")
                            .replace('<', "%3C")
                            .replace('>', "%3E"),
                    )
                    .ok()
                })
                .map(String::from)
                .unwrap_or_else(|| s.to_owned()),
        )
    }
}

/// Both contexts are needed: a parent chooses block or inline rendering.
pub(super) struct RenderedChunk {
    pub block: String,
    pub inline: String,
}

impl Renderer {
    pub(super) fn page(&mut self, body: ElementRef) -> String {
        let mut depth: usize = 0;
        for edge in body.traverse() {
            match edge {
                Edge::Open(_) => depth += 1,
                Edge::Close(node) => {
                    // Render a band bottom-up so recursive block, inline and list walks stop here.
                    if depth >= 48
                        && depth % 48 < 4
                        && let Some(e) = ElementRef::wrap(node)
                    {
                        let chunk = RenderedChunk {
                            block: self.block(e),
                            inline: self.inline(e),
                        };
                        self.chunks.insert(node.id(), chunk);
                    }
                    depth -= 1;
                }
            }
        }
        self.blocks(body)
    }
}

pub(super) fn visible_text(element: ElementRef) -> String {
    let mut text = String::new();
    for edge in element.traverse() {
        match edge {
            Edge::Open(n) if n.value().is_text() => text.push_str(n.value().as_text().unwrap()),
            Edge::Open(n) | Edge::Close(n) if text_boundary(n.value()) => text.push(' '),
            _ => {}
        }
    }
    collapse(&text)
}

fn text_boundary(n: &Node) -> bool {
    n.as_element()
        .is_some_and(|e| e.name() == "br" || super::blocks::is_block(e.name()))
}
