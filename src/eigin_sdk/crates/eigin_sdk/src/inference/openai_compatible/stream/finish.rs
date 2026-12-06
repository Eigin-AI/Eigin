use super::super::{adapters::Adapter, reasoning::ReasoningCapture, types::*};
use super::StreamParser;

impl StreamParser {
    pub(super) fn finish(&mut self, reason: &str) -> Result<(), InferenceError> {
        if self.output.refused {
            return Err(InferenceError::PolicyStop);
        }
        match reason {
            "length" => return Err(InferenceError::OutputLimit),
            "stop" | "tool_calls" => {}
            _ => return Err(InferenceError::PolicyStop),
        }
        if let Some(history) = self
            .reasoning
            .as_ref()
            .and_then(ReasoningCapture::completed)
        {
            self.output
                .events
                .push_back(InferenceEvent::ReasoningHistory { history });
        }
        let gemini_calls = matches!(self.adapter, Adapter::Gemini) && !self.calls.is_empty();
        let finish = if reason == "tool_calls" || gemini_calls {
            self.finish_tools()?
        } else {
            InferenceFinishReason::Stop
        };
        self.output.events.push_back(self.performance.event());
        self.output
            .events
            .push_back(InferenceEvent::Finished { reason: finish });
        self.output.done = true;
        Ok(())
    }

    fn finish_tools(&mut self) -> Result<InferenceFinishReason, InferenceError> {
        if self.unreadable_chunk || self.calls.values().any(|p| !p.has_identity()) {
            return Err(InferenceError::InvalidData {
                reason: "Incomplete tool batch".into(),
            });
        }
        if !self.metadata.is_empty() {
            self.output
                .events
                .push_back(InferenceEvent::ProviderMetadata {
                    values: std::mem::take(&mut self.metadata),
                });
        }
        if self.calls.is_empty() {
            return Ok(InferenceFinishReason::Stop);
        }
        for (_, pending) in std::mem::take(&mut self.calls) {
            let call = pending.finish(&self.tools_accepting_empty_object);
            self.output
                .events
                .push_back(InferenceEvent::ToolCall { call });
        }
        Ok(InferenceFinishReason::ToolCalls)
    }
}
