use super::super::types::*;
use super::{StreamParser, wire::ToolDelta};

pub(super) struct PendingCall {
    pub(super) call: InferenceToolCall,
    received_argument_fragment: bool,
}

impl StreamParser {
    pub(super) fn tool(&mut self, delta: &ToolDelta) {
        if let Some(signature) = delta
            .extra_content
            .as_ref()
            .and_then(|e| e.google.as_ref())
            .and_then(|g| g.thought_signature.as_ref())
        {
            self.metadata
                .insert("thought_signature".into(), signature.clone());
        }
        if delta.has_no_call_fields() {
            return;
        }
        let key = self.call_key(delta);
        let pending = self.calls.entry(key).or_insert_with(|| PendingCall {
            call: InferenceToolCall {
                kind: "function".into(),
                ..Default::default()
            },
            received_argument_fragment: false,
        });
        pending.append(delta);
    }

    fn call_key(&mut self, delta: &ToolDelta) -> i64 {
        if let Some(index) = delta.index {
            index
        } else if let Some(id) = &delta.id {
            self.calls
                .iter()
                .find(|(_, c)| &c.call.id == id)
                .map(|(k, _)| *k)
                .unwrap_or_else(|| {
                    let key = self.next_index;
                    self.next_index += 1;
                    key
                })
        } else {
            0
        }
    }
}

impl PendingCall {
    pub(super) fn has_identity(&self) -> bool {
        !self.call.id.is_empty() && !self.call.name.is_empty()
    }

    fn append(&mut self, delta: &ToolDelta) {
        let call = &mut self.call;
        if let Some(id) = &delta.id {
            call.id = id.clone();
        }
        if let Some(kind) = &delta.kind {
            call.kind = kind.clone();
        }
        if let Some(function) = &delta.function {
            if let Some(name) = &function.name {
                call.name = name.clone();
            }
            if let Some(args) = &function.arguments {
                self.received_argument_fragment = true;
                call.arguments.push_str(args);
            }
        }
    }

    pub(super) fn finish(
        mut self,
        tools_accepting_empty_object: &std::collections::HashSet<String>,
    ) -> InferenceToolCall {
        let explicitly_empty = self.received_argument_fragment && self.call.arguments.is_empty();
        if explicitly_empty && tools_accepting_empty_object.contains(&self.call.name) {
            self.call.arguments = "{}".into();
        }
        self.call
    }
}

impl ToolDelta {
    fn has_no_call_fields(&self) -> bool {
        matches!(
            self,
            Self {
                index: None,
                kind: None,
                id: None,
                function: None,
                ..
            }
        )
    }
}
