use crate::{Assessment, Candidate, Input, Part, StopReason};

/// Screen all parts of one revision in input order. The stub performs no detection or I/O.
pub fn screen(candidate: Candidate<'_>) -> Vec<Assessment> {
    candidate
        .parts
        .into_iter()
        .map(|part| screen_part(&candidate.revision_id, part))
        .collect()
}

/// Screen a single part from the given revision.
pub fn screen_part(revision_id: &str, part: Part<'_>) -> Assessment {
    let reason = match part.input {
        Input::Text(_) => StopReason::Unimplemented,
        Input::Unsupported => StopReason::UnsupportedInput,
    };
    Assessment::unassessed(part.into_identity(revision_id), reason)
}

/// Record the host's decision to skip screening this part.
pub fn policy_skip(revision_id: &str, part: Part<'_>) -> Assessment {
    Assessment::unassessed(part.into_identity(revision_id), StopReason::PolicySkip)
}
