//! Shared limits and single-line validation for discussion text.
use anyhow::{Result, ensure};

pub(crate) const MAX_TEXT: usize = 4096;
pub(super) const MAX_ACKNOWLEDGMENT: usize = 56;

/// Reject controls and invisible formatting before display or storage.
pub(crate) fn plain_text(value: &str) -> bool {
    !value.chars().any(|c| {
        c.is_control()
            || matches!(c,
        '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' |
        '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    })
}

pub(super) fn check_text(value: &str) -> Result<()> {
    ensure!(
        !value.trim().is_empty() && value.len() <= MAX_TEXT,
        "Use 1–4096 bytes of text"
    );
    ensure!(plain_text(value), "Use a single line of plain text");
    Ok(())
}
