use super::{Renderer, chrome};
use crate::text::markdown::{MarkdownOutput, truncate_markdown};
use scraper::Html;
use url::Url;

/// Render a page as Markdown, optionally resolving relative URLs and limiting output.
#[uniffi::export]
pub fn html_to_markdown(
    html: String,
    base_url: Option<String>,
    limit: Option<u32>,
) -> MarkdownOutput {
    let mut doc = Html::parse_document(&html);
    let mut renderer = Renderer {
        base: base_url.and_then(|s| Url::parse(&s).ok()),
        ..Renderer::default()
    };
    let links = renderer.strip_chrome(&mut doc);
    let body = doc
        .root_element()
        .child_elements()
        .find(|e| e.value().name() == "body");
    let mut markdown = body.map(|e| renderer.page(e)).unwrap_or_default();
    while markdown.contains("\n\n\n") {
        markdown = markdown.replace("\n\n\n", "\n\n");
    }
    let markdown = chrome::with_navigation(markdown.trim().to_owned(), links);
    match limit {
        Some(n) => truncate_markdown(markdown, n),
        None => MarkdownOutput {
            markdown,
            was_truncated: false,
            warnings: vec![],
        },
    }
}
