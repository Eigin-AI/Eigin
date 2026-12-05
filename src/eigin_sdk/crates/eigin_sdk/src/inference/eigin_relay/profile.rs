use crate::model_catalog::CatalogModelFamily;

/// Family allowlist for a persisted Relay profile ID. Unknown profiles fail closed.
#[uniffi::export]
pub fn relay_profile_families(profile_id: String) -> Vec<CatalogModelFamily> {
    use CatalogModelFamily::{Anthropic, Corti, Mistral, OpenAi};
    match profile_id.as_str() {
        "european" => vec![Mistral, Corti],
        "claude" => vec![Anthropic],
        "chatgpt" => vec![OpenAi],
        _ => vec![],
    }
}
