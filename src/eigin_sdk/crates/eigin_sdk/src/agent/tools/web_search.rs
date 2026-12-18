use crate::{
    http::{HttpOperation, HttpTransport},
    inference::{InferenceToolCall, InferenceToolDefinition, local::LocalToolResult},
    relay::{RelayApiClient, RelayApiError, RelaySearchQuery},
    screening::{
        ToolFieldFormat, ToolPartOrigin, ToolResultPolicy, ToolScreeningField,
        relay_screening_source,
    },
    text::markdown::truncate_markdown,
};
use serde_json::{Value, json};
use std::sync::Arc;

#[cfg(test)]
mod tests;

const UNAVAILABLE: &str =
    "Web search is unavailable right now. Try again later; avoid retrying immediately.";

/// Relay-backed web search with host-selected region and context budget.
#[derive(uniffi::Object)]
pub struct SearchTool {
    client: Arc<RelayApiClient>,
    transport: Arc<dyn HttpTransport>,
    region: Option<String>,
    limit: u32,
}

#[uniffi::export]
impl SearchTool {
    /// Bind Relay and networking for this inventory. Each search opens its own exchange.
    #[uniffi::constructor]
    pub fn new(
        client: Arc<RelayApiClient>,
        transport: Box<dyn HttpTransport>,
        region: Option<String>,
        compact: bool,
    ) -> Arc<Self> {
        Arc::new(Self {
            client,
            transport: transport.into(),
            region,
            limit: if compact { 1500 } else { 20_000 },
        })
    }

    /// The model-facing web search contract.
    pub fn definition(&self) -> InferenceToolDefinition {
        InferenceToolDefinition {
            name: "web_search".into(),
            description: "Search the web. Returns plain-text results.".into(),
            parameters_json: json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "The search query."},
                    "focus": {
                        "type": "string",
                        "description": "Optional: Restrict results to a curated set of trusted sites for a topic.",
                        "enum": ["recipes", "books", "games", "music"]
                    }
                },
                "required": ["query"]
            }).to_string(),
        }
    }
}

impl SearchTool {
    pub(crate) async fn execute(
        &self,
        call: &InferenceToolCall,
        args: &Value,
        scope: &crate::agent::tool_registry::PendingHttpRequests,
    ) -> (LocalToolResult, Option<ToolResultPolicy>) {
        let (envelope, format, is_error) = match self.search(args, scope).await {
            Ok((output, format)) => (output, format, false),
            Err(message) => (json!({"errors": [message]}), ToolFieldFormat::Json, true),
        };
        let result = LocalToolResult {
            tool_call_id: call.id.clone(),
            // Match Foundation's sorted JSON envelope and escaped slashes.
            content: envelope.to_string().replace('/', "\\/"),
            is_error,
        };
        (result, Some(policy(format)))
    }

    async fn search(
        &self,
        args: &Value,
        scope: &crate::agent::tool_registry::PendingHttpRequests,
    ) -> Result<(Value, ToolFieldFormat), &'static str> {
        if !args.is_object() {
            return Err("Invalid JSON arguments");
        }
        let query = args["query"]
            .as_str()
            .filter(|s| !s.trim_matches(horizontal_whitespace).is_empty())
            .ok_or("Missing or empty 'query' parameter")?;
        let request = RelaySearchQuery {
            query: query.into(),
            region: self.region.clone(),
            focus: args["focus"].as_str().map(str::to_owned),
        };
        let operation = HttpOperation::with_transport(self.transport.clone());
        if !scope.track(&operation) {
            return Err(UNAVAILABLE);
        }
        let response = self
            .client
            .search(operation, request)
            .await
            .map_err(failure_message)?;
        if response.is_empty() {
            return Err(UNAVAILABLE);
        }
        let output = truncate_markdown(response, self.limit);
        let mut envelope = json!({"result": {"content": output.markdown, "query": query}});
        if !output.warnings.is_empty() {
            envelope["warnings"] = json!(output.warnings);
        }
        let format = if output.was_truncated {
            ToolFieldFormat::PlainText
        } else {
            ToolFieldFormat::Json
        };
        Ok((envelope, format))
    }
}

// Foundation's .whitespaces includes zero-width space and excludes line breaks.
fn horizontal_whitespace(c: char) -> bool {
    c == '\u{200b}'
        || (c.is_whitespace() && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}

fn failure_message(error: RelayApiError) -> &'static str {
    match error {
        RelayApiError::RateLimit { .. } => {
            "Web search is temporarily at capacity (rate limited). Retrying in a few minutes may succeed; avoid immediate repeated retries."
        }
        RelayApiError::ServiceUnavailable { .. }
        | RelayApiError::Network { .. }
        | RelayApiError::Upstream { .. } => {
            "Web search is temporarily unavailable — the search service could not be reached. It may recover shortly."
        }
        _ => UNAVAILABLE,
    }
}

fn policy(format: ToolFieldFormat) -> ToolResultPolicy {
    ToolResultPolicy {
        fields: vec![
            ToolScreeningField {
                name: "query".into(),
                format: None,
                origin: ToolPartOrigin::Unknown,
                sources: vec![],
            },
            ToolScreeningField {
                name: "content".into(),
                format: Some(format),
                origin: ToolPartOrigin::External,
                sources: vec![relay_screening_source("search".into())],
            },
        ],
        error_origin: Some(ToolPartOrigin::System),
    }
}
