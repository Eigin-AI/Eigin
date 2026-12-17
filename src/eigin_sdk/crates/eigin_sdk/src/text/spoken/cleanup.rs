use super::SpokenTextLocale;
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use regex::Captures;

pub(super) fn message(input: &str, locale: SpokenTextLocale) -> String {
    let markdown = prepare_markdown(input, locale);
    let visible = visible_text(&markdown);
    let spoken = remove_symbols(&visible);

    join_lines(&spoken)
}

fn prepare_markdown(input: &str, locale: SpokenTextLocale) -> String {
    input
        .lines()
        .filter(|line| !divider(line.trim()))
        .map(|line| locale.leading_date(line.trim_start()))
        .collect::<Vec<_>>()
        .join("\n")
}

fn join_lines(visible: &str) -> String {
    let mut output = String::new();

    for line in visible.lines() {
        let line = line.trim().trim_start_matches("• ");
        if line.is_empty() {
            paragraph(&mut output);
            continue;
        }
        append_line(&mut output, line);
    }

    normalize_pauses(&output)
}

fn append_line(output: &mut String, line: &str) {
    if !output.is_empty() && !output.ends_with('\n') {
        if !output.ends_with(['.', '!', '?', ':', ';', ',']) {
            output.push('.')
        }
        output.push(' ');
    }
    output.push_str(line);
}

fn normalize_pauses(output: &str) -> String {
    let text = output
        .replace(" — ", ", ")
        .replace(" – ", ", ")
        .replace(['—', '–'], ", ");
    pattern!(r"[^\S\n]+").replace_all(&text, " ").into_owned()
}

fn visible_text(markdown: &str) -> String {
    let mut visible = String::new();
    let mut previous = 0;
    let mut link_start = None;

    for (event, span) in Parser::new(markdown).into_offset_iter() {
        match event {
            Event::Start(Tag::Link { .. }) => link_start = Some(span.start),
            Event::End(TagEnd::Link) => link_start = None,
            Event::End(TagEnd::Heading(_)) => finish_heading(&mut visible),
            Event::Text(text) | Event::Code(text) => {
                let gap = markdown.get(previous..span.start).unwrap_or_default();
                let within_link = link_start.is_some_and(|start| previous > start);
                append_gap(&mut visible, gap, within_link);
                visible.push_str(&text);
                previous = span.end;
            }
            _ => {}
        }
    }

    visible
}

// Source gaps preserve paragraph boundaries across lists and other blocks.
fn append_gap(output: &mut String, gap: &str, within_link: bool) {
    match gap.matches('\n').count() {
        0 => {}
        1 if !output.ends_with('\n') => output.push(if within_link { ' ' } else { '\n' }),
        _ => paragraph(output),
    }
}

fn remove_symbols(visible: &str) -> String {
    // Keep degrees and table separators until pronunciation and pause handling.
    pattern!(r"[[\p{So}\p{Sm}\p{Emoji_Modifier}\u{fe0f}\u{200d}]--[°|~+=−×÷]]")
        .replace_all(visible, " ")
        .into_owned()
}

pub(super) fn operators(input: &str, locale: SpokenTextLocale) -> String {
    let (equals, times, divided) = match locale {
        SpokenTextLocale::UsEnglish => ("equals", "times", "divided by"),
        SpokenTextLocale::Danish => ("lig med", "gange", "divideret med"),
    };

    pattern!(r"[+=−×÷]")
        .replace_all(input, |c: &Captures| {
            let word = match &c[0] {
                "+" => "plus",
                "−" => "minus",
                "×" => times,
                "÷" => divided,
                _ => equals,
            };
            format!(" {word} ")
        })
        .into_owned()
}

fn finish_heading(output: &mut String) {
    if !output.ends_with(['.', '!', '?', ':']) {
        output.push('.')
    }
    paragraph(output);
}

fn paragraph(text: &mut String) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push_str("\n\n")
    }
}

fn divider(line: &str) -> bool {
    if line.contains('|') && line.chars().all(|c| "|:- \t".contains(c)) {
        return true;
    }
    pattern!(r"^(?:(?:-\s*){3,}|(?:\*\s*){3,}|(?:_\s*){3,})$").is_match(line)
}

pub(super) fn punctuation(input: &str, approximately: &str) -> String {
    let text = input
        .replace('~', &format!("{approximately} "))
        .replace(['/', '_', '='], " ")
        .replace(['(', ')', '|'], ", ");
    let text = pattern!(r"[^\p{L}\p{N}\p{M}\s.,;:!?'-]").replace_all(&text, "");
    let text = pattern!(r"[^\S\n]+").replace_all(&text, " ");
    let text = pattern!(r"\s*[,.;:!?](?:\s*[,.;:!?])*").replace_all(&text, |c: &Captures| {
        c[0].chars()
            .rev()
            .max_by_key(|ch| match ch {
                '.' | '!' | '?' => 3,
                ':' | ';' => 2,
                ',' => 1,
                _ => 0,
            })
            .unwrap_or(',')
            .to_string()
    });

    text.trim_start_matches(|c: char| c.is_whitespace() || ",;:".contains(c))
        .trim_end_matches(|c: char| c.is_whitespace() || ",;".contains(c))
        .to_owned()
}
