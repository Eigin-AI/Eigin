//! A headless SDK turn using the same providers as one-off inference.
mod request;
mod tools;

use super::connection::{Connection, Provider};
use clap::Args;
use eigin_sdk::{
    agent::{TurnFailure, TurnSignals, chat_turn::*, tool_registry::TurnToolRegistry},
    conversation::ConversationMessage,
    inference::{
        InferenceToolCall, local::LocalToolResult, request_driver::RequestError,
        routing::ModelRouter,
    },
};
use futures::future::BoxFuture;
use std::sync::Arc;

type Error = Box<dyn std::error::Error>;

#[derive(Args)]
pub(crate) struct Turn {
    #[command(flatten)]
    connection: Connection,
    #[arg(long)]
    model: String,
    #[arg(long)]
    prompt: String,
    /// Allow these tools for this turn: print, web_search (Relay), mcp__cli__<name>.
    #[arg(long, num_args = 1..)]
    tools: Vec<String>,
    /// Unauthenticated MCP endpoint for tools in the cli namespace.
    #[arg(long)]
    mcp_url: Option<String>,
}

impl Turn {
    pub(crate) async fn run(self) -> Result<(), Error> {
        let tools = tools::registry(&self.connection, self.tools, self.mcp_url).await?;
        let host = Host {
            provider: Arc::new(self.connection.provider(true)?),
            tools: tools.clone(),
        };
        let input = ChatTurnInput {
            messages: vec![ConversationMessage {
                role: "user".into(),
                content: Some(self.prompt),
                ..Default::default()
            }],
            tools,
            model: self.model,
            initial_instruction: None,
            allow_interruption_recovery: false,
            propagate_stream_cancellation: true,
        };
        let turn = ChatTurn::new(input, ModelRouter::new(), Arc::new(host));
        let cancel = turn.clone();
        ctrlc::set_handler(move || cancel.cancel())?;
        // Provider errors can contain the raw request, including tool arguments.
        let output = turn.run().await.map_err(|error| match error {
            ChatTurnError::Cancelled => "Turn cancelled",
            _ => "Chat turn failed",
        })?;
        let answer = output
            .last()
            .filter(|entry| entry.message.role == "assistant")
            .and_then(|entry| entry.message.content.as_deref())
            .ok_or("Missing final answer")?;
        println!("{answer}");
        Ok(())
    }
}

struct Host {
    provider: Arc<Provider>,
    tools: Option<Arc<TurnToolRegistry>>,
}

impl ChatTurnHost for Host {
    fn prepare(
        &self,
        context: TurnContext,
        _: Arc<InlineTurnTools>,
    ) -> BoxFuture<'_, Result<PreparedTurnRequest, RequestError>> {
        Box::pin(async move { Ok(request::prepare(self.provider.clone(), context)) })
    }

    fn invoke_host_tool(
        &self,
        handle: String,
        call: InferenceToolCall,
        completion: ToolCompletion,
    ) -> BoxFuture<'_, ToolExecution> {
        Box::pin(async move {
            let (content, is_error) = if handle == tools::PRINT {
                eprintln!("print called");
                ("Printed.", false)
            } else {
                ("Unknown native tool", true)
            };
            completion.complete(
                LocalToolResult {
                    tool_call_id: call.id,
                    content: content.into(),
                    is_error,
                },
                None,
            )
        })
    }

    fn refresh_tools(&self) -> BoxFuture<'_, Option<Arc<TurnToolRegistry>>> {
        Box::pin(async { self.tools.clone() })
    }

    fn signals(&self, _: TurnSignalBoundary) -> BoxFuture<'_, TurnSignals> {
        Box::pin(async { TurnSignals::default() })
    }

    fn classify_failure(&self, _: &RequestError) -> TurnFailure {
        TurnFailure::Terminal
    }
}
