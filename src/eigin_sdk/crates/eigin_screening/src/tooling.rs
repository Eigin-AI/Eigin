use crate::canonical::{MAX_PART_BYTES, readable_unit, segment};
use crate::{Assessment, Budget, Part, budget::Deadline, classifier, screen};
use classifier::cache::ASSET;
pub use classifier::{
    checkpoint::FORMAT,
    features::{DIM, Features},
};

/// SHA-256 of the embedded checkpoint.
pub const DIGEST: &str = "b9b0d65a99339a7b31f8f491dff51cbc2d93c7efa0df0b58edd0b552a1901ddc";

/// Canonical training unit with the same readability and size limits as inference.
pub fn canonical(text: &str) -> Option<String> {
    if text.len() > MAX_PART_BYTES {
        return None;
    }
    let value = segment(text, None, text.into(), None)?.canonical;
    readable_unit(&value).then_some(value)
}

/// Verify that offline training reproduced the entire shipped checkpoint.
pub fn matches_checkpoint(bytes: &[u8]) -> bool {
    use sha2::{Digest, Sha256};
    bytes == ASSET
        && format!("{:x}", Sha256::digest(bytes)) == DIGEST
        && classifier::embedded(|| false).is_some()
}

/// Run only the deterministic baseline, irrespective of origin.
pub fn rules_only(revision: &str, part: Part<'_>) -> Assessment {
    screen::evaluate(revision, part, Deadline::start(Budget::default()), false).0
}

/// Replay the default checks, retaining the completed margin for offline evaluation only.
pub fn evaluate(revision: &str, part: Part<'_>) -> (Assessment, Option<f32>) {
    screen::evaluate(revision, part, Deadline::start(Budget::default()), true)
}

#[test]
fn bundled_weights_match_the_selected_checkpoint() {
    assert!(matches_checkpoint(ASSET));
}
