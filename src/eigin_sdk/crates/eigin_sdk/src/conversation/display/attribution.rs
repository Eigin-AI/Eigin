use serde::Deserialize;

use super::ConversationAttributionSource;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Attribution {
    #[serde(rename = "type")]
    kind: String,
    source: String,
}

pub(super) fn parse(text: &str) -> Option<ConversationAttributionSource> {
    let payload: Attribution = serde_json::from_str(text).ok()?;
    match (payload.kind.as_str(), payload.source.as_str()) {
        ("attribution", "apple-weather") => Some(ConversationAttributionSource::AppleWeather),
        _ => None,
    }
}
