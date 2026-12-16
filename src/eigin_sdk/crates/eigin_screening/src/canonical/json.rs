//! Read the original spelling of every JSON key and string value.
use super::{Segment, segment};
use crate::{StopReason, tool_result::object::validate};
use serde_json::value::RawValue;

const MAX_JSON_STRINGS: usize = 4096;

pub(super) fn strings(
    text: &str,
    deadline: Option<&super::Deadline>,
) -> Result<(Vec<Segment>, Option<StopReason>), StopReason> {
    let raw = serde_json::from_str::<&RawValue>(text).map_err(|_| StopReason::InvalidFormat)?;
    validate(raw, 0, deadline).map_err(|reason| match reason {
        "timeout" => StopReason::Timeout,
        "nesting_limit" => StopReason::InputLimit,
        _ => StopReason::InvalidFormat,
    })?;

    // Validation fixes the structure; stream offsets preserve duplicate values and escapes.
    let mut cursor = 0;
    let mut strings = Vec::new();
    let mut readable = false;
    while let Some(next) = text[cursor..].find('"') {
        if strings.len() == MAX_JSON_STRINGS {
            return Ok((strings, Some(StopReason::InputLimit)));
        }
        let start = cursor + next;
        let mut stream = serde_json::Deserializer::from_str(&text[start..]).into_iter::<String>();
        let decoded = stream
            .next()
            .and_then(Result::ok)
            .ok_or(StopReason::InvalidFormat)?;
        cursor = start + stream.byte_offset();
        let view = segment(text, Some(start + 1), decoded, deadline).ok_or(StopReason::Timeout)?;
        let key = text[cursor..].trim_start().starts_with(':');
        readable |= !key && !view.canonical.trim().is_empty();
        strings.push(view);
    }
    Ok((strings, (!readable).then_some(StopReason::Unreadable)))
}
