use super::types::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Mistral is the only reasoning replay format this provider supports.
pub(super) const MISTRAL_REASONING_FORMAT: &str = "mistral-content-v1";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct MistralReasoningPart {
    #[serde(rename = "type")]
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking: Option<Vec<MistralReasoningPart>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    closed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    signature: Option<String>,
}

pub(super) struct ReasoningCapture {
    origin: InferenceReasoningOrigin,
    parts: Vec<MistralReasoningPart>,
    valid: bool,
}

impl ReasoningCapture {
    pub fn new(origin: InferenceReasoningOrigin) -> Self {
        Self {
            origin,
            parts: vec![],
            valid: true,
        }
    }

    pub fn invalidate(&mut self) {
        self.valid = false;
    }

    pub fn append(&mut self, content: &Value) {
        if content.is_null() {
            return;
        }
        let plain = content.is_string();
        let incoming = if let Some(text) = content.as_str() {
            vec![MistralReasoningPart {
                kind: "text".into(),
                text: Some(text.into()),
                thinking: None,
                closed: None,
                signature: None,
            }]
        } else {
            match serde_json::from_value::<Vec<MistralReasoningPart>>(content.clone()) {
                Ok(parts) => parts,
                Err(_) => {
                    self.invalidate();
                    return;
                }
            }
        };
        for part in incoming {
            self.append_part(part, plain);
        }
    }

    fn append_part(&mut self, part: MistralReasoningPart, plain: bool) {
        if !matches!(part.kind.as_str(), "text" | "thinking") {
            self.invalidate();
            return;
        }
        if part.has_non_text_thinking() {
            self.invalidate();
        }
        let Some(last) = self.parts.last_mut() else {
            self.parts.push(part);
            return;
        };
        if last.is_open_thinking() {
            self.valid &= last.merge_thinking(part);
        } else if plain && last.kind == "text" {
            last.text
                .get_or_insert_default()
                .push_str(part.text.as_deref().unwrap_or(""));
        } else {
            self.parts.push(part);
        }
    }

    pub fn completed(&self) -> Option<InferenceReasoningHistory> {
        if !self.valid || !has_completed_thinking(&self.parts) {
            return None;
        }
        let thinking: String = self
            .parts
            .iter()
            .filter(|p| p.kind == "thinking")
            .flat_map(|p| p.thinking.iter().flatten())
            .filter_map(|p| p.text.as_deref())
            .collect();
        Some(InferenceReasoningHistory {
            origin: self.origin.clone(),
            format: MISTRAL_REASONING_FORMAT.into(),
            payload: serde_json::to_vec(&self.parts).ok()?,
            visible_text: self
                .parts
                .iter()
                .filter(|p| p.kind == "text")
                .filter_map(|p| p.text.as_deref())
                .collect(),
            additional_input_tokens: crate::context::estimate_text(thinking)
                + self.parts.len() as i64 * 4,
        })
    }
}

impl MistralReasoningPart {
    fn has_non_text_thinking(&self) -> bool {
        self.kind == "thinking"
            && self
                .thinking
                .iter()
                .flatten()
                .any(|part| part.kind != "text")
    }

    fn is_open_thinking(&self) -> bool {
        self.kind == "thinking" && self.closed == Some(false)
    }

    fn merge_thinking(&mut self, part: Self) -> bool {
        if part.kind != "thinking" {
            return false;
        }
        self.thinking
            .get_or_insert_default()
            .extend(part.thinking.unwrap_or_default());
        if part.closed.is_some() {
            self.closed = part.closed;
        }
        let Some(signature) = part.signature else {
            return true;
        };
        let previous = self.signature.replace(signature);
        previous.is_none() || previous == self.signature
    }
}

fn has_completed_thinking(parts: &[MistralReasoningPart]) -> bool {
    parts.iter().any(|part| part.kind == "thinking")
        && parts.iter().all(|part| part.closed != Some(false))
}
