use super::{Renderer, collapse, ticks};
use scraper::{ElementRef, Node};
pub(super) fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "body"
            | "canvas"
            | "caption"
            | "center"
            | "dd"
            | "details"
            | "dialog"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hgroup"
            | "hr"
            | "html"
            | "legend"
            | "li"
            | "main"
            | "menu"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "summary"
            | "table"
            | "tbody"
            | "tfoot"
            | "thead"
            | "tr"
            | "td"
            | "th"
            | "ul"
    )
}

fn has_block(e: ElementRef, depth: usize) -> bool {
    is_block(e.value().name()) || depth > 0 && e.child_elements().any(|c| has_block(c, depth - 1))
}

fn flush(out: &mut Vec<String>, loose: &mut Vec<String>) {
    if !loose.is_empty() {
        out.push(collapse(&loose.join(" ")));
        loose.clear();
    }
}

fn append_nonempty(to: &mut Vec<String>, value: String) {
    if !value.is_empty() {
        to.push(value);
    }
}

impl Renderer {
    pub(super) fn blocks(&self, e: ElementRef) -> String {
        let mut out = vec![];
        let mut loose = vec![];
        for n in e.children() {
            if let Some(c) = ElementRef::wrap(n) {
                if has_block(c, 8) {
                    flush(&mut out, &mut loose);
                    append_nonempty(&mut out, self.block(c));
                } else {
                    append_nonempty(&mut loose, self.inline(c));
                }
            } else if let Node::Text(t) = n.value()
                && !t.trim().is_empty()
            {
                loose.push(t.to_string());
            }
        }
        flush(&mut out, &mut loose);
        out.join("\n\n")
    }

    pub(super) fn block(&self, e: ElementRef) -> String {
        if let Some(chunk) = self.chunks.get(&e.id()) {
            return chunk.block.clone();
        }
        let tag = e.value().name();
        match tag {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let s = self.blocks(e);
                if s.is_empty() {
                    s
                } else {
                    format!("{} {s}", "#".repeat(tag[1..].parse().unwrap()))
                }
            }
            "p" => collapse(&self.inline_children(e)),
            "hr" => "---".into(),
            "ul" | "ol" => self.list(e, 0),
            "blockquote" => self
                .blocks(e)
                .lines()
                .map(|l| {
                    if l.is_empty() {
                        ">".into()
                    } else {
                        format!("> {l}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n"),
            "pre" => pre(e),
            "table" => self.table(e),
            "dl" => e
                .child_elements()
                .filter_map(|c| {
                    let s = collapse(&self.inline_children(c));
                    if s.is_empty() {
                        return None;
                    }
                    match c.value().name() {
                        "dt" => Some(format!("**{s}**")),
                        "dd" => Some(format!(": {s}")),
                        _ => None,
                    }
                })
                .collect::<Vec<_>>()
                .join("\n"),
            _ => self.blocks(e),
        }
    }

    fn list(&self, e: ElementRef, depth: usize) -> String {
        if let Some(chunk) = self.chunks.get(&e.id()) {
            let indent = "    ".repeat(depth);
            return chunk
                .block
                .lines()
                .map(|line| format!("{indent}{line}"))
                .collect::<Vec<_>>()
                .join("\n");
        }
        let mut lines = vec![];
        let start = e
            .attr("start")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(1);
        let indent = "    ".repeat(depth);
        for (i, li) in e
            .child_elements()
            .filter(|c| c.value().name() == "li")
            .enumerate()
        {
            let (text, nested) = self.list_item(li, depth);
            if !text.is_empty() {
                let marker = if e.value().name() == "ol" {
                    format!("{}.", start.saturating_add(i as i64))
                } else {
                    "-".into()
                };
                lines.push(format!("{indent}{marker} {}{text}", checkbox(li)))
            }
            lines.extend(nested.into_iter().filter(|s| !s.is_empty()))
        }
        lines.join("\n")
    }

    fn list_item(&self, li: ElementRef, depth: usize) -> (String, Vec<String>) {
        let mut parts = vec![];
        let mut nested = vec![];
        for child in li.children() {
            if let Node::Text(t) = child.value() {
                parts.push(t.to_string());
                continue;
            }
            let Some(c) = ElementRef::wrap(child) else {
                continue;
            };
            match c.value().name() {
                "ul" | "ol" => nested.push(self.list(c, depth + 1)),
                "p" => parts.push(collapse(&self.inline_children(c))),
                tag if is_block(tag) => nested.push(self.block(c)),
                _ => parts.push(self.inline(c)),
            }
        }
        let text = collapse(&parts.join(" "));
        (text, nested)
    }

    fn table(&self, e: ElementRef) -> String {
        let mut rows = vec![];
        for row in descendants_in(e, "tr", "table") {
            let cells = row
                .descendent_elements()
                .filter(|c| {
                    matches!(c.value().name(), "th" | "td") && parent_tag(*c, "tr") == Some(row)
                })
                .map(|c| collapse(&self.inline_children(c)).replace('|', "\\|"))
                .collect::<Vec<_>>();
            rows.push(cells)
        }
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        if width == 0 {
            return String::new();
        }
        // GFM permits missing trailing cells. Bound padding on very sparse tables.
        let cells: usize = rows.iter().map(Vec::len).sum();
        let pad_body = width.saturating_mul(rows.len()) <= cells.saturating_mul(2);
        rows[0].resize(width, String::new());
        rows.insert(1, vec!["---".to_owned(); width]);
        rows.into_iter()
            .map(|mut row| {
                if pad_body {
                    row.resize(width, String::new());
                }
                format!("| {} |", row.join(" | "))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn parent_tag<'a>(e: ElementRef<'a>, tag: &str) -> Option<ElementRef<'a>> {
    e.ancestors()
        .filter_map(ElementRef::wrap)
        .find(|p| p.value().name() == tag)
}

fn descendants_in<'a>(
    e: ElementRef<'a>,
    tag: &'static str,
    parent: &'static str,
) -> impl Iterator<Item = ElementRef<'a>> {
    e.descendent_elements()
        .filter(move |c| c.value().name() == tag && parent_tag(*c, parent) == Some(e))
}

fn pre(e: ElementRef) -> String {
    let text = e.text().collect::<String>();
    let text = text.trim();
    if text.is_empty() {
        return String::new();
    }
    let fence = ticks(text, 3);
    let lang = e
        .descendent_elements()
        .find(|c| c.value().name() == "code")
        .and_then(|c| c.attr("class"))
        .unwrap_or("")
        .split_whitespace()
        .find_map(|s| {
            s.strip_prefix("language-")
                .or_else(|| s.strip_prefix("lang-"))
        })
        .unwrap_or("");
    format!("{fence}{lang}\n{text}\n{fence}")
}

fn checkbox(li: ElementRef) -> &'static str {
    let Some(input) = li.descendent_elements().find(|c| {
        c.value().name() == "input"
            && c.attr("type")
                .is_some_and(|s| s.eq_ignore_ascii_case("checkbox"))
    }) else {
        return "";
    };
    if li.text().any(|s| s.contains(['▢', '☐', '☑', '✓', '✔'])) {
        return "";
    }
    if input
        .attr("checked")
        .is_some_and(|s| !s.eq_ignore_ascii_case("false"))
    {
        "[x] "
    } else {
        "[ ] "
    }
}
