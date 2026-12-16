use crate::{Assessment, Candidate, Part, StopReason, canonical::PreparedInput};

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
    let input = part.input;
    let prepared = PreparedInput::new(part.into_identity(revision_id), input);
    let reason = prepared.incomplete.unwrap_or(StopReason::Unimplemented);
    Assessment::unassessed(prepared.identity, reason)
}

/// Record the host's decision to skip screening this part.
pub fn policy_skip(revision_id: &str, part: Part<'_>) -> Assessment {
    Assessment::unassessed(part.into_identity(revision_id), StopReason::PolicySkip)
}
