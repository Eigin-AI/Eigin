use super::super::types::*;
use super::events::*;
use crate::inference::streaming::{EventParser, ParsedEvents};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct StreamParser {
    output: ParsedEvents,
    event: Option<String>,
    tools: HashMap<i64, InferenceToolCall>,
    finish: Option<InferenceFinishReason>,
    performance: crate::inference::streaming::Performance,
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
        if self.output.done || self.output.error.is_some() {
            return;
        }

        if let Some(event) = line.strip_prefix(b"event: ") {
            self.event = std::str::from_utf8(event).ok().map(str::to_owned);
            return;
        }
        let Some(payload) = line.strip_prefix(b"data: ") else {
            return;
        };
        let Some(event) = self.event.as_deref() else {
            return;
        };

        let handled = match event {
            "content_block_start" => {
                serde_json::from_slice(payload).map(|start| self.start_block(start))
            }
            "content_block_delta" => {
                serde_json::from_slice(payload).map(|delta| self.delta_block(delta))
            }
            "message_delta" => {
                serde_json::from_slice(payload).map(|delta| self.delta_message(delta))
            }
            "content_block_stop" => {
                self.stop_block(payload);
                Ok(())
            }
            "message_stop" => {
                self.stop_message();
                Ok(())
            }
            "error" => {
                self.stream_error(payload);
                Ok(())
            }
            _ => Ok(()),
        };
        if handled.is_ok() {
            self.event = None;
        }
    }

    fn eof(&mut self) {
        if !self.output.done && self.output.error.is_none() {
            self.output.error = Some(InferenceError::Interrupted);
        }
        self.output.done = true;
    }
}

impl StreamParser {
    fn start_block(&mut self, start: BlockStart) {
        let block = start.content_block;
        match block.r#type.as_str() {
            "text" => {
                if let Some(text) = block.text.filter(|text| !text.is_empty()) {
                    self.push_text(text);
                }
            }
            "tool_use" => {
                if let (Some(id), Some(name)) = (block.id, block.name) {
                    self.start_tool(start.index, id, name);
                }
            }
            _ => {}
        }
    }

    fn start_tool(&mut self, index: i64, id: String, name: String) {
        if !name.is_empty() {
            self.performance.useful_output();
        }
        self.tools.insert(
            index,
            InferenceToolCall {
                id,
                name,
                kind: "function".into(),
                arguments: String::new(),
            },
        );
    }

    fn delta_block(&mut self, delta: BlockDelta) {
        match delta.delta.r#type.as_str() {
            "text_delta" => {
                if let Some(text) = delta.delta.text {
                    self.push_text(text);
                }
            }
            "input_json_delta" => self.append_arguments(delta.index, delta.delta.partial_json),
            _ => {}
        }
    }

    fn push_text(&mut self, text: String) {
        if !text.is_empty() {
            self.performance.useful_output();
        }
        self.output
            .events
            .push_back(InferenceEvent::ContentDelta { text });
    }

    fn append_arguments(&mut self, index: i64, partial: Option<String>) {
        let (Some(tool), Some(partial)) = (self.tools.get_mut(&index), partial) else {
            return;
        };
        if !partial.is_empty() {
            self.performance.useful_output();
        }
        tool.arguments.push_str(&partial);
    }

    fn stop_block(&mut self, payload: &[u8]) {
        let Ok(stop) = serde_json::from_slice::<BlockStop>(payload) else {
            return;
        };
        let Some(mut call) = self.tools.remove(&stop.index) else {
            return;
        };
        if call.arguments.is_empty() {
            call.arguments = "{}".into();
        }
        self.output
            .events
            .push_back(InferenceEvent::ToolCall { call });
    }

    fn delta_message(&mut self, delta: MessageDelta) {
        if let Some(usage) = delta.usage {
            self.performance.tokens(
                usage
                    .get("output_tokens")
                    .and_then(serde_json::Value::as_u64),
                usage
                    .pointer("/output_tokens_details/thinking_tokens")
                    .and_then(serde_json::Value::as_u64),
            );
        }
        if let Some(reason) = delta.delta.stop_reason {
            match reason.as_str() {
                "tool_use" => self.finish = Some(InferenceFinishReason::ToolCalls),
                "end_turn" | "stop_sequence" => self.finish = Some(InferenceFinishReason::Stop),
                "max_tokens" => self.output.error = Some(InferenceError::OutputLimit),
                _ => self.output.error = Some(InferenceError::PolicyStop),
            }
        }
    }

    fn stop_message(&mut self) {
        if let Some(reason) = self.finish.clone().filter(|_| self.tools.is_empty()) {
            self.output.events.push_back(self.performance.event());
            self.output
                .events
                .push_back(InferenceEvent::Finished { reason });
            self.output.done = true;
        } else {
            self.output.error = Some(InferenceError::Interrupted);
        }
    }

    fn stream_error(&mut self, payload: &[u8]) {
        if let Ok(error) = serde_json::from_slice::<StreamError>(payload) {
            self.output.error = Some(InferenceError::Http {
                status: 500,
                body: Some(format!("{}: {}", error.error.r#type, error.error.message)),
            });
        }
    }
}
