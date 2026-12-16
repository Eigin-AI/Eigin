/// Markdown ready for the host, plus warnings about lost content.
#[derive(uniffi::Record)]
pub struct MarkdownOutput {
    pub markdown: String,
    /// The character limit cut the original Markdown.
    pub was_truncated: bool,
    pub warnings: Vec<String>,
}
