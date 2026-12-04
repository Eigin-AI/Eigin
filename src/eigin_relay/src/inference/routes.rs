//! Server-owned provider routing policy for chat and synthetic probes.

use bytes::Bytes;
use serde_json::{Map, Value};

use crate::error::AppError;

pub(super) enum RoutingStrategy {
    Direct,
    Named,
}

impl RoutingStrategy {
    pub(super) fn for_provider(id: &str) -> Self {
        match id {
            "eurouter" => Self::Named,
            _ => Self::Direct,
        }
    }

    pub(super) fn supports(
        &self,
        name: Option<&str>,
        routes: &std::collections::HashMap<String, super::catalog::ProviderRoute>,
    ) -> bool {
        match self {
            Self::Direct => name.is_none() && routes.is_empty(),
            Self::Named => name
                .and_then(|name| routes.get(name))
                .is_some_and(|route| route.is_valid()),
        }
    }
}

impl super::catalog::ProviderRoute {
    fn is_valid(&self) -> bool {
        self.fields
            .get("rule_id")
            .and_then(Value::as_str)
            .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
            && self
                .fields
                .get("provider")
                .and_then(|p| p.get("data_collection"))
                .and_then(Value::as_str)
                == Some("deny")
    }
}

// Unknown fields could override server-owned routing policy.
const CHAT_FIELDS: &[&str] = &[
    "model",
    "messages",
    "stream",
    "stream_options",
    "prompt_cache_key",
    "cache_control",
    "max_tokens",
    "max_completion_tokens",
    "temperature",
    "top_p",
    "stop",
    "tools",
    "tool_choice",
    "parallel_tool_calls",
    "reasoning_effort",
    "response_format",
    "frequency_penalty",
    "presence_penalty",
    "seed",
];

/// Apply the route selected by the resolved model catalog entry.
pub(super) fn apply(
    body: Bytes,
    name: Option<&str>,
    routes: &std::collections::HashMap<String, super::catalog::ProviderRoute>,
) -> Result<Bytes, AppError> {
    if routes.is_empty() && name.is_none() {
        return Ok(body);
    }
    let route = name
        .and_then(|name| routes.get(name))
        .ok_or_else(|| AppError::ServiceUnavailable("missing provider route".into()))?;
    let mut request: Map<String, Value> = serde_json::from_slice(&body)
        .map_err(|_| AppError::BadRequest("expected a chat request object".into()))?;
    if request
        .keys()
        .any(|key| !CHAT_FIELDS.contains(&key.as_str()))
    {
        return Err(AppError::BadRequest(
            "unsupported routed chat parameter".into(),
        ));
    }
    request.extend(route.fields.clone());
    serde_json::to_vec(&request)
        .map(Bytes::from)
        .map_err(|_| AppError::Internal("could not serialize routed request".into()))
}
