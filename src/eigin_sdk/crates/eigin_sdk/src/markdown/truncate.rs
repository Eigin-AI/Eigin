use super::MarkdownOutput;
use unicode_segmentation::UnicodeSegmentation;

/// Shorten Markdown at a paragraph, line, or word boundary within the character limit.
#[uniffi::export]
pub fn truncate_markdown(mut markdown: String, limit: u32) -> MarkdownOutput {
    let mut warnings = Vec::new();
    let cutoff = markdown
        .grapheme_indices(true)
        .nth(limit as usize)
        .map(|(end, _)| end);
    if let Some(end) = cutoff {
        markdown.truncate(end);
        trim_to_boundary(&mut markdown);
        warnings.push(format!("Content truncated to {limit} characters."));
    }
    MarkdownOutput {
        markdown,
        warnings,
        was_truncated: cutoff.is_some(),
    }
}

fn trim_to_boundary(markdown: &mut String) {
    let mut line = None;
    let mut space = None;
    let mut paragraph = None;
    let mut previous_newline = false;
    for (index, grapheme) in markdown.grapheme_indices(true) {
        match grapheme {
            "\n" => {
                line = Some(index);
                if previous_newline {
                    paragraph = line;
                }
            }
            " " => space = Some(index),
            _ => {}
        }
        previous_newline = grapheme == "\n";
    }
    if let Some(boundary) = paragraph.or(line) {
        *markdown = markdown[..boundary].trim().to_owned();
    } else if let Some(boundary) = space {
        markdown.truncate(boundary);
    }
}
