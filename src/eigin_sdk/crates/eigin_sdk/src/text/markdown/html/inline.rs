use super::{Renderer, blocks::is_block, chrome::useful, collapse, ticks};
use scraper::{ElementRef, Node};
fn escape(input: &str) -> String {
    let mut out = String::new();
    let mut start = true;
    let mut iter = input.chars().peekable();
    while let Some(c) = iter.next() {
        if c == '\n' {
            start = true;
            out.push(c);
            continue;
        }
        if start && c.is_ascii_digit() {
            push_number(c, &mut iter, &mut out);
            start = false;
            continue;
        }
        if needs_escape(c, start, iter.peek().copied()) {
            out.push('\\');
            out.push(c);
            continue;
        }
        if !c.is_whitespace() {
            start = false
        }
        out.push(c)
    }
    out
}

fn push_number(c: char, iter: &mut std::iter::Peekable<std::str::Chars<'_>>, out: &mut String) {
    let mut n = 1;
    out.push(c);
    while let Some(&d) = iter.peek().filter(|d| d.is_ascii_digit()) {
        out.push(d);
        iter.next();
        n += 1;
    }
    if n <= 9 && (*iter).clone().take(2).eq(['.', ' ']) {
        out.push('\\')
    }
}

fn needs_escape(c: char, start: bool, next: Option<char>) -> bool {
    matches!(c, '\\' | '`' | '*' | '_' | '[' | ']')
        || c == '<' && next.is_some_and(|n| n.is_alphabetic())
        || start && matches!(c, '#' | '>' | '-' | '+')
}

fn href(s: &str) -> String {
    s.replace('(', "%28")
        .replace(')', "%29")
        .replace(' ', "%20")
}

impl Renderer {
    pub(super) fn inline_children(&self, e: ElementRef) -> String {
        let mut s = String::new();
        for n in e.children() {
            if let Node::Text(t) = n.value() {
                s.push_str(&escape(t))
            } else if let Some(c) = ElementRef::wrap(n) {
                s.push_str(&self.inline(c))
            }
        }
        s
    }

    pub(super) fn inline(&self, e: ElementRef) -> String {
        if let Some(chunk) = self.chunks.get(&e.id()) {
            return chunk.inline.clone();
        }
        let tag = e.value().name();
        match tag {
            "a" => self.link(e),
            "img" => self.image(e),
            "br" => "\n".into(),
            "hr" => String::new(),
            "code" | "kbd" | "tt" | "samp" | "var" => self.code_span(e),
            _ => self.inline_container(e),
        }
    }
    fn link(&self, e: ElementRef) -> String {
        let text = collapse(&self.inline_children(e));
        let raw = e.attr("href").unwrap_or("").trim();
        if raw.starts_with('#') {
            return if useful(&text) { text } else { String::new() };
        }
        match self.resolve(raw) {
            Some(url) if text.is_empty() || text == url => url,
            Some(url) => format!("[{text}]({})", href(&url)),
            None => text,
        }
    }

    fn image(&self, e: ElementRef) -> String {
        let Some(src) = self.resolve(e.attr("src").unwrap_or("")) else {
            return String::new();
        };
        let alt = image_label(e);
        let suffix = image_title(e);
        format!("![{alt}]({}{suffix})", href(&src))
    }

    fn code_span(&self, e: ElementRef) -> String {
        let s = super::renderer::visible_text(e);
        let s = s.trim();
        if s.is_empty() {
            return String::new();
        }
        let fence = ticks(s, 1);
        let pad = if s.starts_with('`') || s.ends_with('`') {
            " "
        } else {
            ""
        };
        format!("{fence}{pad}{s}{pad}{fence}")
    }

    fn inline_container(&self, e: ElementRef) -> String {
        let tag = e.value().name();
        let s = self.inline_children(e);
        let marker = match tag {
            "strong" | "b" => "**",
            "em" | "i" => "*",
            "del" | "s" | "strike" => "~~",
            _ if is_block(tag) && !s.is_empty() => return format!("\n{s}"),
            _ => return s,
        };
        let s = collapse(&s);
        if s.is_empty() {
            s
        } else {
            format!("{marker}{s}{marker}")
        }
    }
}

fn image_label(e: ElementRef) -> String {
    collapse(e.attr("alt").unwrap_or(""))
        .replace('[', "\\[")
        .replace(']', "\\]")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

fn image_title(e: ElementRef) -> String {
    let title = e.attr("title").unwrap_or("").trim();
    if title.is_empty() {
        String::new()
    } else {
        format!(" \"{}\"", title.replace('"', "\\\""))
    }
}
