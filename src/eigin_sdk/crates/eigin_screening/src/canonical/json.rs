//! Read the original spelling of every JSON key and string value.
use super::{Segment, SegmentKind, segment};
use crate::{StopReason, tool_result::object::validate};
use serde_json::value::RawValue;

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
    let limit = deadline.map_or(super::MAX_JSON_STRINGS, |d| d.max_json_strings);
    let mut cursor = 0;
    let mut strings = Vec::new();
    let mut readable = false;
    while let Some(next) = text[cursor..].find('"') {
        if strings.len() == limit {
            return Ok((strings, Some(StopReason::InputLimit)));
        }
        let start = cursor + next;
        let mut stream = serde_json::Deserializer::from_str(&text[start..]).into_iter::<String>();
        let decoded = stream
            .next()
            .and_then(Result::ok)
            .ok_or(StopReason::InvalidFormat)?;
        cursor = start + stream.byte_offset();
        let mut view =
            segment(text, Some(start + 1), decoded, deadline).ok_or(StopReason::Timeout)?;
        view.kind = if text[cursor..].trim_start().starts_with(':') {
            SegmentKind::JsonKey
        } else {
            readable |= !view.canonical.trim().is_empty();
            SegmentKind::JsonValue
        };
        strings.push(view);
    }
    Ok((strings, (!readable).then_some(StopReason::Unreadable)))
}
