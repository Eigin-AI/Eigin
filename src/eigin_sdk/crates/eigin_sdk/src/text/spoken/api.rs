use super::{cleanup, pronunciation::normalize};

/// Language used for pronunciation and speech vocabulary.
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum SpokenTextLocale {
    /// US English.
    UsEnglish,
    /// Danish.
    Danish,
}

/// Prepare Markdown for synthesis, preserving paragraph breaks for the host.
#[uniffi::export]
pub fn prepare_for_speech(markdown: String, locale: SpokenTextLocale) -> String {
    let text = cleanup::message(&markdown, locale);
    text.split("\n\n")
        .map(|paragraph| normalize(paragraph, locale))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}
