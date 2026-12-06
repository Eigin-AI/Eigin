use crate::inference::streaming::{EventParser, ParsedEvents};
use serde_json::Value;
mod finish;
mod performance;
mod tool_calls;
mod wire;

use super::{adapters::Adapter, reasoning::ReasoningCapture, types::*};
use std::collections::{BTreeMap, HashMap, HashSet};
use wire::{CompletionChoice, CompletionChunk, project_content};

pub(super) struct StreamParser {
    output: ParsedEvents,
    adapter: Adapter,
    text_only: bool,
    calls: BTreeMap<i64, tool_calls::PendingCall>,
    tools_accepting_empty_object: HashSet<String>,
    unreadable_chunk: bool,
    next_index: i64,
    metadata: HashMap<String, String>,
    reasoning: Option<ReasoningCapture>,
    bytes_seen: usize,
    performance: crate::inference::streaming::Performance,
    finish_reason: Option<String>,
}

impl StreamParser {
    pub fn new(adapter: Adapter, input: &InferenceCompletionInput) -> Self {
        let reasoning =
            if !input.text_only && matches!(adapter, Adapter::Mistral { reasoning: true }) {
                input.reasoning_origin.clone().map(ReasoningCapture::new)
            } else {
                None
            };
        Self {
            output: ParsedEvents::default(),
            adapter,
            text_only: input.text_only,
            calls: BTreeMap::new(),
            tools_accepting_empty_object: adapter.tools_accepting_empty_object(input),
            unreadable_chunk: false,
            next_index: 1000,
            metadata: HashMap::new(),
            reasoning,
            bytes_seen: 0,
            performance: Default::default(),
            finish_reason: None,
        }
    }

    pub fn line(&mut self, line: &[u8]) {
        if self.output.done || self.output.error.is_some() {
            return;
        }
        let Some(payload) = line.strip_prefix(b"data:") else {
            return;
        };
        let payload = payload.strip_prefix(b" ").unwrap_or(payload);
        if payload == b"[DONE]" {
            self.eof();
            return;
        }
        self.bytes_seen += payload.len();
        if self.bytes_seen > 16 * 1024 * 1024 {
            self.output.error = Some(InferenceError::LimitExceeded {
                limit: "16 MiB stream data".into(),
            });
            return;
        }
        self.observe_performance(payload);
        if let Err(error) = self.chunk(payload) {
            self.output.error = Some(if self.output.refused {
                InferenceError::PolicyStop
            } else {
                error
            });
        }
    }

    fn chunk(&mut self, payload: &[u8]) -> Result<(), InferenceError> {
        if let Some(error) = provider_error(payload) {
            return Err(error);
        }
        let chunk = match serde_json::from_slice::<CompletionChunk>(payload) {
            Ok(chunk) => chunk,
            Err(error) => return self.invalid_chunk(error.into()),
        };
        let Some(choice) = chunk.choices.first() else {
            return Ok(());
        };
        let visible = match project_content(choice.delta.content.as_ref()) {
            Ok(visible) => visible,
            Err(error) => return self.invalid_chunk(error),
        };
        if !self.text_only {
            self.capture_delta(choice);
        }
        if let Some(text) = visible {
            self.output
                .events
                .push_back(InferenceEvent::ContentDelta { text });
        }
        if !self.text_only {
            self.capture_tools_and_finish(choice);
        }
        Ok(())
    }

    fn invalid_chunk(&mut self, error: InferenceError) -> Result<(), InferenceError> {
        self.unreadable_chunk = true;
        if let Some(reasoning) = &mut self.reasoning {
            reasoning.invalidate();
        }
        if self.text_only { Err(error) } else { Ok(()) }
    }

    fn capture_delta(&mut self, choice: &CompletionChoice) {
        if let Some(refusal) = &choice.delta.refusal
            && !refusal.is_empty()
        {
            self.output.events.push_back(InferenceEvent::ContentDelta {
                text: refusal.clone(),
            });
            self.output.refused = true;
        }
        if let (Some(reasoning), Some(content)) = (&mut self.reasoning, &choice.delta.content) {
            reasoning.append(content);
        }
    }

    fn capture_tools_and_finish(&mut self, choice: &CompletionChoice) {
        if let Some(calls) = &choice.delta.tool_calls {
            for delta in calls {
                self.tool(delta);
            }
        }
        if let Some(reason) = &choice.finish_reason {
            self.finish_reason = Some(reason.clone());
        }
    }

    pub fn eof(&mut self) {
        if self.output.done || self.output.error.is_some() {
            return;
        }
        if self.text_only {
            self.output.done = true;
        } else if let Some(reason) = self.finish_reason.take() {
            if let Err(error) = self.finish(&reason) {
                self.output.error = Some(error);
            }
        } else {
            self.output.error = Some(if self.output.refused {
                InferenceError::PolicyStop
            } else {
                InferenceError::Interrupted
            });
        }
    }
}

impl EventParser for StreamParser {
    fn start(&mut self) {
        self.performance.start();
    }
    fn received_chunk(&mut self) {
        self.performance.received_chunk();
    }
    fn output(&self) -> &ParsedEvents {
        &self.output
    }
    fn output_mut(&mut self) -> &mut ParsedEvents {
        &mut self.output
    }
    fn line(&mut self, line: &[u8]) {
        self.line(line);
    }
    fn eof(&mut self) {
        self.eof();
    }
}

fn provider_error(payload: &[u8]) -> Option<InferenceError> {
    let value = serde_json::from_slice::<Value>(payload).ok()?;
    value["error"]["type"].as_str()?;
    let message = value["error"]["message"].as_str()?;
    Some(InferenceError::Http {
        status: 0,
        body: Some(message.into()),
    })
}
