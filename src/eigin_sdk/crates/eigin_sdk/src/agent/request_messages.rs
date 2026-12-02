use super::{TurnContinuation, chat_turn::TurnContext};
use crate::{conversation::*, prompts::catalog::PromptCatalog};

/// Assemble one inference round. History origins index initial messages followed by turn output.
/// The result is request-local: recovery instructions never enter the stored transcript.
#[uniffi::export]
pub fn turn_request_messages(context: TurnContext) -> Vec<PreparedConversationMessage> {
    let messages = context
        .initial_messages
        .into_iter()
        .chain(context.output.into_iter().map(|e| e.message))
        .enumerate()
        .map(|(index, message)| PreparedConversationMessage {
            origin: PreparedConversationOrigin::History {
                source_index: index as u64,
            },
            message,
        })
        .collect();
    let instruction = context
        .initial_instruction
        .or_else(|| context.continuation.map(continuation_instruction));
    if let Some(instruction) = instruction {
        conversation_append_hint(messages, SystemHint::new(vec![instruction]))
    } else {
        messages
    }
}

const MISSING_REPLY_PROMPT: &str = "hints/continuation/missing_reply.jinja";
const INTERRUPTED_PROMPT: &str = "hints/continuation/interrupted.jinja";

fn continuation_instruction(reason: TurnContinuation) -> String {
    let template = match reason {
        TurnContinuation::MissingReply => MISSING_REPLY_PROMPT,
        TurnContinuation::Interrupted => INTERRUPTED_PROMPT,
    };
    PromptCatalog::default_catalog()
        .render(template.into(), Default::default())
        .expect("embedded continuation prompt contract")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuation_prompts_exist_and_need_no_parameters() {
        let catalog = PromptCatalog::default_catalog();
        catalog
            .validate_usages(
                [MISSING_REPLY_PROMPT, INTERRUPTED_PROMPT]
                    .into_iter()
                    .map(|name| (name.to_owned(), vec![]))
                    .collect(),
            )
            .unwrap();
        for reason in [
            TurnContinuation::MissingReply,
            TurnContinuation::Interrupted,
        ] {
            assert!(!continuation_instruction(reason).trim().is_empty());
        }
    }
}
