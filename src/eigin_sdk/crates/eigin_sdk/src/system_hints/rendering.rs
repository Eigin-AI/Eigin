use super::{SystemHintSection, text};
use crate::prompts::catalog::{PromptCatalog, PromptCatalogError};

/// Renders a catalog template with the whitespace behavior of hint sources.
pub(super) fn render(
    name: &str,
    parameters: &[(&str, &str)],
) -> Result<String, PromptCatalogError> {
    render_raw(name, parameters).map(|value| text::trim(&value).to_owned())
}

pub(super) fn render_raw(
    name: &str,
    parameters: &[(&str, &str)],
) -> Result<String, PromptCatalogError> {
    PromptCatalog::default_catalog().render(
        format!("hints/{name}.jinja"),
        parameters
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect(),
    )
}

/// Wraps ordered nonempty bodies; whitespace-only bodies remain present.
pub(super) fn assemble_system_hint(
    sections: &[(SystemHintSection, String)],
) -> Option<std::sync::Arc<crate::conversation::SystemHint>> {
    let sections: Vec<_> = sections
        .iter()
        .filter(|(_, body)| !body.is_empty())
        .map(|(section, body)| format!("## {}\n\n{body}", section.title()))
        .collect();
    let hint = crate::conversation::SystemHint::new(sections);
    (!hint.is_empty()).then_some(hint)
}
