use unicode_segmentation::UnicodeSegmentation;

/// Locale-bound presentation shared by native and browser composition.
pub(super) struct TextProcessing {
    lists: icu_list::ListFormatter,
}

impl TextProcessing {
    pub fn new(locale: &str) -> Result<Self, super::SystemHintError> {
        let locale: icu_locale_core::Locale =
            locale
                .parse()
                .map_err(|_| super::SystemHintError::Configuration {
                    message: "Invalid BCP-47 locale".into(),
                })?;
        let lists = icu_list::ListFormatter::try_new_and(
            locale.into(),
            icu_list::options::ListFormatterOptions::default()
                .with_length(icu_list::options::ListLength::Wide),
        )
        .map_err(|error| super::SystemHintError::Configuration {
            message: error.to_string(),
        })?;
        Ok(Self { lists })
    }

    pub fn join_list(&self, values: &[String]) -> String {
        self.lists
            .format(values.iter().map(String::as_str))
            .to_string()
    }
}

pub(super) fn words(text: &str) -> Vec<String> {
    let segmenter = icu_segmenter::WordSegmenter::new_auto(Default::default());
    let mut start = 0;
    segmenter
        .segment_str(text)
        .iter_with_word_type()
        .filter_map(|(end, kind)| {
            let word = &text[start..end];
            start = end;
            kind.is_word_like().then(|| word.to_owned())
        })
        .collect()
}

pub(super) fn sentences(text: &str) -> Vec<String> {
    let segmenter = icu_segmenter::SentenceSegmenter::new(Default::default());
    let mut start = 0;
    segmenter
        .segment_str(text)
        .filter_map(|end| {
            let sentence = &text[start..end];
            start = end;
            (!sentence.is_empty()).then(|| sentence.to_owned())
        })
        .collect()
}

/// Foundation's whitespace/newline trimming includes NEXT LINE and zero-width space.
pub(super) fn trim(value: &str) -> &str {
    value.trim_matches(|c: char| c.is_whitespace() || c == '\u{200b}')
}

pub(super) fn truncate(value: &str, limit: usize) -> String {
    let mut graphemes = value.graphemes(true);
    let prefix: String = graphemes.by_ref().take(limit).collect();
    if graphemes.next().is_some() {
        prefix + "…"
    } else {
        prefix
    }
}
