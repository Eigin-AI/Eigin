/// Markdown ready for the host, plus warnings about lost content.
#[derive(uniffi::Record)]
pub struct MarkdownOutput {
    pub markdown: String,
    pub warnings: Vec<String>,
}
