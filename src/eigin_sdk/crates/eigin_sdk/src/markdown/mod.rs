/// Convert HTML documents to Markdown.
pub mod html;
mod output;
mod truncate;

pub use html::html_to_markdown;
pub use output::MarkdownOutput;
pub use truncate::truncate_markdown;
