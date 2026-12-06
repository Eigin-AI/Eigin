use super::types::*;
use serde_json::Value;
use std::collections::HashSet;

const GEMINI_HOST: &str = "generativelanguage.googleapis.com";
const MISTRAL_HOST: &str = "api.mistral.ai";
const OPENROUTER_HOST: &str = "openrouter.ai";

#[derive(Clone, Copy, Debug)]
pub(super) enum Adapter {
    Default,
    Gemini,
    Mistral { reasoning: bool },
    OpenRouterAnthropic,
    RelayAnthropic,
}

impl Adapter {
    pub fn select(base: &str, input: &InferenceCompletionInput) -> Self {
        if base.contains(GEMINI_HOST) {
            return Self::Gemini;
        }
        if url::Url::parse(base)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .as_deref()
            == Some(MISTRAL_HOST)
        {
            return Self::Mistral { reasoning: true };
        }
        match input.model_family {
            Some(InferenceModelFamily::Google) => Self::Gemini,
            Some(InferenceModelFamily::Mistral) => Self::Mistral {
                reasoning: input.is_relay,
            },
            Some(InferenceModelFamily::Anthropic) if input.is_relay => Self::RelayAnthropic,
            Some(InferenceModelFamily::Anthropic) if base.contains(OPENROUTER_HOST) => {
                Self::OpenRouterAnthropic
            }
            _ => Self::Default,
        }
    }
}

impl Adapter {
    pub fn tools_accepting_empty_object(self, input: &InferenceCompletionInput) -> HashSet<String> {
        if !matches!(self, Self::RelayAnthropic) {
            return HashSet::new();
        }
        input
            .tools
            .iter()
            .flatten()
            .filter(|tool| accepts_empty_object(&tool.parameters_json))
            .map(|tool| tool.name.clone())
            .collect()
    }
}

/// Recognizes simple object schemas with no parameters or only optional ones.
fn accepts_empty_object(schema: &str) -> bool {
    let Ok(Value::Object(mut fields)) = serde_json::from_str(schema) else {
        return false;
    };
    if let Some(required) = fields.remove("required")
        && !required.as_array().is_some_and(Vec::is_empty)
    {
        return false;
    }
    if let Some(additional) = fields.remove("additionalProperties")
        && !additional.is_boolean()
    {
        return false;
    }
    fields.remove("type").is_some_and(|v| v == "object")
        && fields.remove("properties").is_some_and(|v| v.is_object())
        && fields.is_empty()
}
